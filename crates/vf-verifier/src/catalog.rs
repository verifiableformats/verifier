//! A catalog of published packs, and the packs one check needs from it.
//!
//! The engine reads a catalog and chooses entries; it never fetches anything. Fetching, checking an archive's
//! digest and its provenance belong to the command.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use serde::Deserialize;
use serde_json::Value;

use crate::pack::{Layer, PackError};
use crate::shape::Shape;

/// The schema of a catalog.
pub const CATALOG_SCHEMA: &str = include_str!("../schema/verifier-catalog-0.schema.json");

static CATALOG_SHAPE: LazyLock<Shape> = LazyLock::new(|| {
    Shape::new(&serde_json::from_str(CATALOG_SCHEMA).expect("the catalog schema is JSON"))
        .expect("the catalog schema compiles")
});

/// One version of one pack, as a catalog lists it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    /// The pack's id.
    pub id: String,
    /// The pack's version.
    pub version: String,
    /// What the pack checks.
    pub says: String,
    /// The GitHub account that publishes the pack.
    pub publisher: String,
    /// Whether the pack is an official pack of the family.
    pub official: bool,
    /// The repository the archive was built from, as owner/name.
    pub repository: String,
    /// The commit the archive was built from.
    pub commit: String,
    /// Where the archive is.
    pub url: String,
    /// The SHA-256 digest of the archive.
    pub sha256: String,
    /// Where the Sigstore bundle of the archive's build provenance is.
    pub provenance: String,
    /// The packs the pack depends on, each id with its exact version.
    #[serde(default)]
    pub depends: BTreeMap<String, String>,
    /// The pack's layer, when it says one.
    #[serde(default)]
    pub layer: Option<Layer>,
    /// The lowest version of the verifier that reads the pack.
    pub verifier: String,
    /// Whether the version must no longer be fetched.
    #[serde(default)]
    pub yanked: bool,
}

impl Entry {
    /// The entry as `id@version`.
    pub fn name(&self) -> String {
        format!("{}@{}", self.id, self.version)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(rename = "$schema")]
    _schema: Option<String>,
    packs: Vec<Entry>,
}

/// The entries of a catalog, each version of each pack once.
#[derive(Clone, Debug, Default)]
pub struct Catalog {
    entries: BTreeMap<(String, String), Entry>,
}

impl Catalog {
    /// Reads a catalog from its bytes.
    ///
    /// # Errors
    ///
    /// When the bytes are not JSON or break the catalog schema; when a pack's version is listed twice; when an entry's
    /// publisher is not the publisher its id names, or the owner of its repository; or when a pack without a publisher
    /// in its id is not official.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, PackError> {
        let value: Value =
            serde_json::from_slice(bytes).map_err(|error| PackError::new("catalog", format!("not JSON: {error}")))?;
        if let Some(mismatch) = CATALOG_SHAPE.mismatches(&value).first() {
            return Err(PackError::new(
                "catalog",
                format!("at {:?}: {}", mismatch.location, mismatch.detail),
            ));
        }
        let file: File = serde_json::from_value(value).map_err(|error| PackError::new("catalog", error.to_string()))?;
        let mut entries = BTreeMap::new();
        for (at, entry) in file.packs.into_iter().enumerate() {
            let fail = |message: String| PackError::new("catalog", format!("at \"/packs/{at}\": {message}"));
            match entry.id.split_once('.') {
                Some((publisher, _)) if publisher != entry.publisher => {
                    return Err(fail(format!(
                        "{} is published by {publisher}, not {}",
                        entry.id, entry.publisher
                    )));
                }
                None if !entry.official => {
                    return Err(fail(format!(
                        "{} has no publisher in its id, which only an official pack may",
                        entry.id
                    )));
                }
                _ => {}
            }
            let owner = entry.repository.split('/').next().unwrap_or_default();
            if !owner.eq_ignore_ascii_case(&entry.publisher) {
                return Err(fail(format!(
                    "{} is in a repository of {owner}, not of its publisher {}",
                    entry.id, entry.publisher
                )));
            }
            let key = (entry.id.clone(), entry.version.clone());
            if entries.contains_key(&key) {
                return Err(fail(format!("{} is listed twice", entry.name())));
            }
            entries.insert(key, entry);
        }
        Ok(Self { entries })
    }

    /// The entry of a pack's version, if the catalog lists it.
    pub fn get(&self, id: &str, version: &str) -> Option<&Entry> {
        self.entries.get(&(id.to_owned(), version.to_owned()))
    }

    /// Every entry, by id and then version.
    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.entries.values()
    }

    /// The entries of the packs asked for and of every pack they depend on, by id, for a verifier of version
    /// `verifier`.
    ///
    /// # Errors
    ///
    /// When a pack is not listed at the version asked, is yanked, needs a newer verifier, or when two versions of one
    /// pack are asked for.
    pub fn resolve(&self, asked: &[(String, String)], verifier: &str) -> Result<Vec<&Entry>, PackError> {
        let fail = |message: String| PackError::new("catalog", message);
        let mut chosen: BTreeMap<&str, &Entry> = BTreeMap::new();
        let mut queue: Vec<(String, String)> = asked.to_vec();
        let mut seen = BTreeSet::new();
        while let Some((id, version)) = queue.pop() {
            if !seen.insert((id.clone(), version.clone())) {
                continue;
            }
            let Some(entry) = self.get(&id, &version) else {
                return Err(fail(format!("{id}@{version} is not listed")));
            };
            if entry.yanked {
                return Err(fail(format!("{} is yanked", entry.name())));
            }
            if compare(verifier, &entry.verifier) == Ordering::Less {
                return Err(fail(format!(
                    "{} needs verifier {} or later, and this is {verifier}",
                    entry.name(),
                    entry.verifier
                )));
            }
            if let Some(other) = chosen
                .insert(&entry.id, entry)
                .filter(|other| other.version != entry.version)
            {
                return Err(fail(format!(
                    "one check uses one version of {}, and both {} and {} are asked for",
                    entry.id, other.version, entry.version
                )));
            }
            queue.extend(entry.depends.iter().map(|(id, version)| (id.clone(), version.clone())));
        }
        Ok(chosen.into_values().collect())
    }
}

/// Compares two versions in Semantic Versioning: a pre-release comes before its release.
fn compare(left: &str, right: &str) -> Ordering {
    fn parts(text: &str) -> (Vec<u64>, Option<&str>) {
        let (core, pre) = match text.split_once('-') {
            Some((core, pre)) => (core, Some(pre)),
            None => (text, None),
        };
        (core.split('.').map(|part| part.parse().unwrap_or(0)).collect(), pre)
    }
    let (left_core, left_pre) = parts(left);
    let (right_core, right_pre) = parts(right);
    left_core.cmp(&right_core).then(match (left_pre, right_pre) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(left), Some(right)) => left.cmp(right),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn entry(id: &str, version: &str) -> Value {
        let publisher = id
            .split_once('.')
            .map_or("verifiableformats", |(publisher, _)| publisher);
        json!({
            "id": id, "version": version, "says": "x", "publisher": publisher, "official": !id.contains('.'),
            "repository": format!("{publisher}/vbf-pack-{id}"), "commit": "a".repeat(40),
            "url": format!("https://example.org/{id}-{version}.tar.gz"), "sha256": "b".repeat(64),
            "provenance": format!("https://example.org/{id}-{version}.tar.gz.sigstore.json"), "verifier": "0.1.0"
        })
    }

    fn catalog(entries: &[Value]) -> Result<Catalog, PackError> {
        Catalog::from_bytes(json!({ "packs": entries }).to_string().as_bytes())
    }

    fn with(mut value: Value, field: &str, set: Value) -> Value {
        value[field] = set;
        value
    }

    fn asked(names: &[&str]) -> Vec<(String, String)> {
        names
            .iter()
            .map(|name| {
                let (id, version) = name.split_once('@').unwrap();
                (id.to_owned(), version.to_owned())
            })
            .collect()
    }

    fn names(entries: &[&Entry]) -> Vec<String> {
        entries.iter().map(|entry| entry.name()).collect()
    }

    #[test]
    fn a_catalog_lists_each_version_once_under_its_publisher() {
        let good = catalog(&[entry("core", "0.1.0"), entry("maria.sushi", "0.1.0")]).unwrap();
        assert_eq!(good.entries().count(), 2);
        assert_eq!(good.get("maria.sushi", "0.1.0").unwrap().publisher, "maria");

        let twice = catalog(&[entry("core", "0.1.0"), entry("core", "0.1.0")]).unwrap_err();
        assert_eq!(
            twice.to_string(),
            "catalog: at \"/packs/1\": core@0.1.0 is listed twice"
        );
        let impostor = catalog(&[with(entry("maria.sushi", "0.1.0"), "publisher", json!("joao"))]).unwrap_err();
        assert!(
            impostor
                .to_string()
                .ends_with("maria.sushi is published by maria, not joao"),
            "{impostor}"
        );
        let elsewhere = catalog(&[with(entry("maria.sushi", "0.1.0"), "repository", json!("joao/sushi"))]).unwrap_err();
        assert!(
            elsewhere
                .to_string()
                .ends_with("is in a repository of joao, not of its publisher maria")
        );
        let unofficial = catalog(&[with(entry("food", "0.1.0"), "official", json!(false))]).unwrap_err();
        assert!(unofficial.to_string().ends_with("which only an official pack may"));
        let unknown = catalog(&[with(entry("food", "0.1.0"), "stars", json!(5))]).unwrap_err();
        assert!(unknown.to_string().starts_with("catalog: at "));
        let plain_http = catalog(&[with(
            entry("food", "0.1.0"),
            "url",
            json!("http://example.org/a.tar.gz"),
        )]);
        assert!(plain_http.is_err());
    }

    #[test]
    fn a_check_takes_the_packs_asked_for_and_their_dependencies() {
        let food = with(
            entry("food", "0.1.0"),
            "depends",
            json!({"core": "0.1.0", "app": "0.1.0"}),
        );
        let app = with(entry("app", "0.1.0"), "depends", json!({"core": "0.1.0"}));
        let sushi = with(entry("maria.sushi", "0.2.0"), "depends", json!({"food": "0.1.0"}));
        let all = catalog(&[entry("core", "0.1.0"), app, food, sushi, entry("core", "0.2.0")]).unwrap();
        assert_eq!(
            names(&all.resolve(&asked(&["maria.sushi@0.2.0"]), "0.1.0").unwrap()),
            ["app@0.1.0", "core@0.1.0", "food@0.1.0", "maria.sushi@0.2.0"]
        );
        assert_eq!(
            all.resolve(&asked(&["food@0.1.0", "core@0.2.0"]), "0.1.0")
                .unwrap_err()
                .to_string(),
            "catalog: one check uses one version of core, and both 0.2.0 and 0.1.0 are asked for"
        );
        assert_eq!(
            all.resolve(&asked(&["food@0.9.0"]), "0.1.0").unwrap_err().to_string(),
            "catalog: food@0.9.0 is not listed"
        );
    }

    #[test]
    fn a_yanked_pack_or_one_for_a_newer_verifier_is_not_taken() {
        let yanked = catalog(&[with(entry("core", "0.1.0"), "yanked", json!(true))]).unwrap();
        assert_eq!(
            yanked
                .resolve(&asked(&["core@0.1.0"]), "0.1.0")
                .unwrap_err()
                .to_string(),
            "catalog: core@0.1.0 is yanked"
        );
        let newer = catalog(&[with(entry("core", "0.1.0"), "verifier", json!("0.3.0"))]).unwrap();
        assert_eq!(
            newer.resolve(&asked(&["core@0.1.0"]), "0.2.9").unwrap_err().to_string(),
            "catalog: core@0.1.0 needs verifier 0.3.0 or later, and this is 0.2.9"
        );
        assert!(newer.resolve(&asked(&["core@0.1.0"]), "0.10.0").is_ok());
        assert!(newer.resolve(&asked(&["core@0.1.0"]), "0.3.0-rc.1").is_err());
    }
}
