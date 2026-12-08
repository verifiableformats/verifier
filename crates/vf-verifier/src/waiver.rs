//! Waivers: a person's record that a rule does not hold at one place of their work, and who may waive what.
//!
//! Only rules of strength practice or desire can be waived. Law and craft rules hold for everyone, and problems of
//! the engine are never waived. The engine never writes a waiver: it reads them and reports which it applied.

use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::functions::is_datetime;
use crate::pack::PackError;
use crate::report;
use crate::rule::Strength;
use crate::shape::Shape;

/// The schema of a waivers file.
pub const WAIVERS_SCHEMA: &str = include_str!("../schema/verifier-waivers-0.schema.json");

static WAIVERS_SHAPE: LazyLock<Shape> = LazyLock::new(|| {
    Shape::new(&serde_json::from_str(WAIVERS_SCHEMA).expect("the waivers schema is JSON"))
        .expect("the waivers schema compiles")
});

/// One waiver: a rule that does not hold at one place, who decided so, why and when.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Waiver {
    /// The code of the rule waived.
    pub rule: String,
    /// The place, as a JSON Pointer; the empty text is the whole file.
    pub at: String,
    /// Who waived it.
    pub by: String,
    /// Why, in plain words.
    pub why: String,
    /// The day it was waived, as YYYY-MM-DD.
    pub when: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(rename = "$schema")]
    _schema: Option<String>,
    waivers: Vec<Waiver>,
}

/// The waivers of one work, read from one file and pinned by its digest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waivers {
    waivers: Vec<Waiver>,
    sha256: String,
}

impl Waivers {
    /// Reads a waivers file.
    ///
    /// # Errors
    ///
    /// When the file cannot be read, is not JSON, breaks the waivers schema, or names a day that does not exist.
    pub fn load(path: impl AsRef<Path>) -> Result<Self, PackError> {
        let path = path.as_ref();
        let name = path.display().to_string();
        let bytes = fs::read(path).map_err(|error| PackError::new(&name, error.to_string()))?;
        Self::from_bytes(&bytes).map_err(|error| PackError::new(&name, error.message))
    }

    /// Reads waivers from the bytes of a waivers file.
    ///
    /// # Errors
    ///
    /// When the bytes are not JSON, break the waivers schema, or name a day that does not exist.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, PackError> {
        let value: serde_json::Value =
            serde_json::from_slice(bytes).map_err(|error| PackError::new("waivers", format!("not JSON: {error}")))?;
        if let Some(mismatch) = WAIVERS_SHAPE.mismatches(&value).first() {
            return Err(PackError::new(
                "waivers",
                format!("at {:?}: {}", mismatch.location, mismatch.detail),
            ));
        }
        let file: File = serde_json::from_value(value).map_err(|error| PackError::new("waivers", error.to_string()))?;
        for (at, waiver) in file.waivers.iter().enumerate() {
            if !is_datetime(&format!("{}T00:00:00Z", waiver.when)) {
                return Err(PackError::new(
                    "waivers",
                    format!("at \"/waivers/{at}/when\": {} is not a day", waiver.when),
                ));
            }
        }
        Ok(Self {
            waivers: file.waivers,
            sha256: report::hex(&Sha256::digest(bytes)),
        })
    }

    /// The waivers, in the order of the file.
    pub fn waivers(&self) -> &[Waiver] {
        &self.waivers
    }

    /// The SHA-256 digest of the file.
    pub fn sha256(&self) -> &str {
        &self.sha256
    }

    /// The waiver of a rule at a place, if there is one.
    pub(crate) fn find(&self, rule: &str, at: &str) -> Option<&Waiver> {
        self.waivers
            .iter()
            .find(|waiver| waiver.rule == rule && waiver.at == at)
    }
}

/// Whether a person may waive a rule of this strength at one place.
pub fn waivable(strength: Strength) -> bool {
    matches!(strength, Strength::Practice | Strength::Desire)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Result<Waivers, PackError> {
        Waivers::from_bytes(text.as_bytes())
    }

    #[test]
    fn a_waiver_names_the_rule_the_place_who_why_and_when() {
        let waivers = read(
            r#"{"waivers": [{"rule": "menu.photo", "at": "/items/1", "by": "Ana", "why": "No photo yet.", "when": "2026-12-08"}]}"#,
        )
        .unwrap();
        assert_eq!(waivers.waivers().len(), 1);
        assert_eq!(waivers.sha256().len(), 64);
        assert!(waivers.find("menu.photo", "/items/1").is_some());
        assert!(waivers.find("menu.photo", "/items/2").is_none());
    }

    #[test]
    fn a_waiver_without_a_reason_or_a_real_day_is_refused() {
        let no_why = r#"{"waivers": [{"rule": "menu.photo", "at": "", "by": "Ana", "why": "", "when": "2026-12-08"}]}"#;
        assert!(read(no_why).unwrap_err().message.starts_with("at \"/waivers/0/why\""));
        let no_day =
            r#"{"waivers": [{"rule": "menu.photo", "at": "", "by": "Ana", "why": "x", "when": "2026-02-30"}]}"#;
        assert_eq!(
            read(no_day).unwrap_err().message,
            "at \"/waivers/0/when\": 2026-02-30 is not a day"
        );
    }

    #[test]
    fn only_practice_and_desire_are_waivable() {
        assert!(!waivable(Strength::Law));
        assert!(!waivable(Strength::Craft));
        assert!(waivable(Strength::Practice));
        assert!(waivable(Strength::Desire));
    }
}
