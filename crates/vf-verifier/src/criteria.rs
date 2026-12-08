//! Criteria: the rules of one wish, written as desires, approved by the person before the work starts.

use std::fs;
use std::path::Path;

use crate::pack::{Pack, PackError};
use crate::rule::Rule;

/// The criteria of a wish: a rules file whose every rule is a desire. A check runs them beside the packs' rules, and
/// they read the values and graphs of every pack of the check.
#[derive(Debug)]
pub struct Criteria {
    pub(crate) pack: Pack,
}

impl Criteria {
    /// Reads a criteria file.
    ///
    /// # Errors
    ///
    /// When the file cannot be read, breaks the rules schema, holds a rule that is not a desire, or a check that does
    /// not compile.
    pub fn load(path: impl AsRef<Path>) -> Result<Self, PackError> {
        let path = path.as_ref();
        let name = path.display().to_string();
        let bytes = fs::read(path).map_err(|error| PackError::new(&name, error.to_string()))?;
        Self::from_bytes(&bytes).map_err(|error| PackError::new(&name, error.message))
    }

    /// Reads criteria from the bytes of a criteria file.
    ///
    /// # Errors
    ///
    /// When the bytes break the rules schema, hold a rule that is not a desire, or a check that does not compile.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, PackError> {
        Pack::criteria(bytes).map(|pack| Self { pack })
    }

    /// The criteria, in the order of the file.
    pub fn rules(&self) -> &[Rule] {
        self.pack.rules()
    }

    /// The SHA-256 digest of the file.
    pub fn sha256(&self) -> &str {
        self.pack.sha256()
    }
}
