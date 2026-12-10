//! The lock of a folder of fetched packs: what each pack was when it was fetched, so that a later check, offline,
//! refuses a pack that changed.

use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::library::Library;
use crate::pack::PackError;
use crate::shape::Shape;

/// The schema of a lock.
pub const LOCK_SCHEMA: &str = include_str!("../schema/verifier-lock-0.schema.json");

/// The name of the lock in a folder of packs.
pub const LOCK_FILE: &str = "packs.lock";

static LOCK_SHAPE: LazyLock<Shape> = LazyLock::new(|| {
    Shape::new(&serde_json::from_str(LOCK_SCHEMA).expect("the lock schema is JSON")).expect("the lock schema compiles")
});

/// One fetched pack, as the lock keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Locked {
    /// The pack's id.
    pub id: String,
    /// The pack's version.
    pub version: String,
    /// The repository the archive was built from, as owner/name.
    pub repository: String,
    /// The commit the archive was built from.
    pub commit: String,
    /// Where the archive was fetched from.
    pub url: String,
    /// The SHA-256 digest of the archive.
    pub archive: String,
    /// The digest of the pack's files as the engine reads them.
    pub sha256: String,
    /// The workflow that built and attested the archive.
    pub builder: String,
}

/// The packs of a folder, by id and version.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lock {
    packs: Vec<Locked>,
}

impl Lock {
    /// A lock of these packs, kept by id and then version.
    pub fn new(mut packs: Vec<Locked>) -> Self {
        packs.sort_by(|left, right| (&left.id, &left.version).cmp(&(&right.id, &right.version)));
        Self { packs }
    }

    /// Reads a lock from its bytes.
    ///
    /// # Errors
    ///
    /// When the bytes are not JSON or break the lock schema.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, PackError> {
        let value: Value =
            serde_json::from_slice(bytes).map_err(|error| PackError::new(LOCK_FILE, format!("not JSON: {error}")))?;
        if let Some(mismatch) = LOCK_SHAPE.mismatches(&value).first() {
            return Err(PackError::new(
                LOCK_FILE,
                format!("at {:?}: {}", mismatch.location, mismatch.detail),
            ));
        }
        let lock: Self = serde_json::from_value(value).map_err(|error| PackError::new(LOCK_FILE, error.to_string()))?;
        Ok(Self::new(lock.packs))
    }

    /// The lock as the bytes of its file.
    ///
    /// # Panics
    ///
    /// Never: a lock is made of texts only.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = serde_json::to_vec_pretty(self).expect("a lock is JSON");
        bytes.push(b'\n');
        bytes
    }

    /// The packs, by id and then version.
    pub fn packs(&self) -> &[Locked] {
        &self.packs
    }

    /// Whether a library holds exactly the locked packs, each with the files it was fetched with.
    ///
    /// # Errors
    ///
    /// When a locked pack is missing or changed, or the library holds a pack the lock does not name.
    pub fn verify(&self, library: &Library) -> Result<(), PackError> {
        for locked in &self.packs {
            let Some(pack) = library.get(&locked.id, &locked.version) else {
                return Err(PackError::new(
                    LOCK_FILE,
                    format!("{}@{} is locked but not in the folder", locked.id, locked.version),
                ));
            };
            if pack.sha256() != locked.sha256 {
                return Err(PackError::new(
                    LOCK_FILE,
                    format!(
                        "{}@{} changed since it was fetched: its files hash to {}, and the lock says {}",
                        locked.id,
                        locked.version,
                        pack.sha256(),
                        locked.sha256
                    ),
                ));
            }
        }
        if let Some(pack) = library.packs().find(|pack| {
            !self
                .packs
                .iter()
                .any(|locked| locked.id == pack.id() && locked.version == pack.version())
        }) {
            return Err(PackError::new(
                LOCK_FILE,
                format!("{}@{} is in the folder but not in the lock", pack.id(), pack.version()),
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::pack::Pack;

    fn pack(id: &str, rules: &str) -> Pack {
        let manifest = format!(r#"{{"id": "{id}", "version": "0.1.0", "says": "x"}}"#);
        Pack::from_files(&BTreeMap::from([
            ("pack.json".to_owned(), manifest.into_bytes()),
            ("rules.json".to_owned(), rules.as_bytes().to_vec()),
        ]))
        .unwrap()
    }

    fn locked(pack: &Pack) -> Locked {
        Locked {
            id: pack.id().to_owned(),
            version: pack.version().to_owned(),
            repository: "verifiableformats/vbf-pack-food".to_owned(),
            commit: "a".repeat(40),
            url: "https://example.org/food-0.1.0.tar.gz".to_owned(),
            archive: "b".repeat(64),
            sha256: pack.sha256().to_owned(),
            builder:
                "https://github.com/verifiableformats/vbf-pack-food/.github/workflows/release.yml@refs/tags/v0.1.0"
                    .to_owned(),
        }
    }

    #[test]
    fn a_lock_reads_back_what_it_wrote() {
        let lock = Lock::new(vec![locked(&pack("food", "[]")), locked(&pack("app", "[]"))]);
        assert_eq!(lock.packs()[0].id, "app");
        assert_eq!(Lock::from_bytes(&lock.to_bytes()).unwrap(), lock);
        assert!(Lock::from_bytes(br#"{"packs": [{"id": "food"}]}"#).is_err());
    }

    #[test]
    fn a_folder_holds_exactly_the_locked_packs_unchanged() {
        let food = pack("food", "[]");
        let lock = Lock::new(vec![locked(&food)]);
        let mut library = Library::default();
        assert_eq!(
            lock.verify(&library).unwrap_err().to_string(),
            "packs.lock: food@0.1.0 is locked but not in the folder"
        );
        library.insert(food).unwrap();
        assert!(lock.verify(&library).is_ok());

        let mut extra = Library::default();
        extra.insert(pack("food", "[]")).unwrap();
        extra.insert(pack("app", "[]")).unwrap();
        assert_eq!(
            lock.verify(&extra).unwrap_err().to_string(),
            "packs.lock: app@0.1.0 is in the folder but not in the lock"
        );

        let mut changed = Library::default();
        let rule =
            r#"[{"id": "food.a", "strength": "craft", "target": "", "check": "true", "says": "x", "origin": "y"}]"#;
        changed.insert(pack("food", rule)).unwrap();
        assert!(
            lock.verify(&changed)
                .unwrap_err()
                .to_string()
                .starts_with("packs.lock: food@0.1.0 changed since it was fetched")
        );
    }
}
