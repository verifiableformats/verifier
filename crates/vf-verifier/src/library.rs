//! A library of packs, where a check finds the packs a file uses and the packs those depend on.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use crate::lock::{LOCK_FILE, Lock};
use crate::pack::{Pack, PackError};

/// Packs by id and version. A check takes from it every pack the file uses and every pack those depend on.
#[derive(Debug, Default)]
pub struct Library {
    packs: BTreeMap<(String, String), Pack>,
}

impl Library {
    /// Reads every pack in a folder: each subfolder that holds a pack.json, in the order of their names. Other
    /// entries are left alone. When the folder holds a `packs.lock`, as `verify fetch` writes, the folder must hold
    /// exactly the packs it locks, each unchanged.
    ///
    /// # Errors
    ///
    /// When the folder cannot be read, a pack cannot be read, two packs have the same id and version, or the folder
    /// does not match its lock.
    pub fn load(dir: impl AsRef<Path>) -> Result<Self, PackError> {
        let dir = dir.as_ref();
        let name = dir.display().to_string();
        let mut folders = Vec::new();
        for entry in fs::read_dir(dir).map_err(|error| PackError::new(&name, error.to_string()))? {
            let path = entry.map_err(|error| PackError::new(&name, error.to_string()))?.path();
            if path.join("pack.json").is_file() {
                folders.push(path);
            }
        }
        folders.sort();
        let mut library = Self::default();
        for folder in folders {
            let pack =
                Pack::load(&folder).map_err(|error| PackError::new(folder.display().to_string(), error.to_string()))?;
            library.insert(pack)?;
        }
        let lock = dir.join(LOCK_FILE);
        if lock.is_file() {
            let bytes =
                fs::read(&lock).map_err(|error| PackError::new(lock.display().to_string(), error.to_string()))?;
            Lock::from_bytes(&bytes)?.verify(&library)?;
        }
        Ok(library)
    }

    /// Adds a pack.
    ///
    /// # Errors
    ///
    /// When the library already holds a pack with the same id and version.
    pub fn insert(&mut self, pack: Pack) -> Result<(), PackError> {
        let key = (pack.id().to_owned(), pack.version().to_owned());
        if self.packs.contains_key(&key) {
            return Err(PackError::new(
                "pack.json",
                format!("the library already holds {}@{}", key.0, key.1),
            ));
        }
        self.packs.insert(key, pack);
        Ok(())
    }

    /// The pack with this id and version, if the library holds it.
    pub fn get(&self, id: &str, version: &str) -> Option<&Pack> {
        self.packs.get(&(id.to_owned(), version.to_owned()))
    }

    /// The versions of a pack the library holds, in the order of their texts.
    pub fn versions(&self, id: &str) -> Vec<&str> {
        self.packs
            .keys()
            .filter(|(held, _)| held == id)
            .map(|(_, version)| version.as_str())
            .collect()
    }

    /// Every pack, by id and then version.
    pub fn packs(&self) -> impl Iterator<Item = &Pack> {
        self.packs.values()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn pack(id: &str, version: &str) -> Pack {
        let manifest = format!(r#"{{"id": "{id}", "version": "{version}", "says": "x"}}"#);
        Pack::from_files(&BTreeMap::from([
            ("pack.json".to_owned(), manifest.into_bytes()),
            ("rules.json".to_owned(), b"[]".to_vec()),
        ]))
        .unwrap()
    }

    #[test]
    fn a_library_holds_one_pack_per_id_and_version() {
        let mut library = Library::default();
        library.insert(pack("food", "0.2.0")).unwrap();
        library.insert(pack("food", "0.1.0")).unwrap();
        assert_eq!(
            library.insert(pack("food", "0.1.0")).unwrap_err().to_string(),
            "pack.json: the library already holds food@0.1.0"
        );
        assert_eq!(library.versions("food"), ["0.1.0", "0.2.0"]);
        assert!(library.get("food", "0.3.0").is_none());
        assert_eq!(library.get("food", "0.2.0").unwrap().version(), "0.2.0");
    }
}
