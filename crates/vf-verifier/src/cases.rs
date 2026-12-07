//! Cases: files, each expected to pass or to have exactly some problem codes, and running them.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::library::Library;
use crate::pack::{Pack, PackError};

/// A list of files, each expected to pass or to have exactly some problem codes.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cases {
    /// What the cases are about.
    #[serde(default)]
    pub description: Option<String>,
    /// The cases.
    pub cases: Vec<Case>,
}

/// One file and what checking it must give.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    /// The pack to check it with, for suites of many packs.
    #[serde(default)]
    pub pack: Option<String>,
    /// The file, relative to the folder of the cases.
    pub file: String,
    /// Whether the file must pass.
    pub valid: bool,
    /// The exact problem codes an invalid file must have.
    #[serde(default)]
    pub problems: Vec<String>,
    /// Why the case exists.
    pub note: String,
}

/// What checking the file of a case gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// The case's file.
    pub file: String,
    /// The problem codes the case expects.
    pub expected: BTreeSet<String>,
    /// The problem codes found.
    pub found: BTreeSet<String>,
}

impl Outcome {
    /// Whether the codes found are exactly the codes expected.
    pub fn passed(&self) -> bool {
        self.expected == self.found
    }
}

impl Cases {
    /// Reads a cases file.
    ///
    /// # Errors
    ///
    /// When the file cannot be read or does not have the shape of cases.
    pub fn load(path: impl AsRef<Path>) -> Result<Self, PackError> {
        let path = path.as_ref();
        let name = path.display().to_string();
        let bytes = fs::read(path).map_err(|error| PackError::new(&name, error.to_string()))?;
        let cases: Self = serde_json::from_slice(&bytes).map_err(|error| PackError::new(&name, error.to_string()))?;
        for case in &cases.cases {
            if case.valid != case.problems.is_empty() {
                return Err(PackError::new(
                    &name,
                    format!(
                        "{}: a valid case lists no problem, an invalid one lists some",
                        case.file
                    ),
                ));
            }
        }
        Ok(cases)
    }

    /// Checks the file of each case, relative to `dir`, with the packs `packs_for` gives for it, finding the packs
    /// they use or depend on in `library`.
    ///
    /// # Errors
    ///
    /// When a file cannot be read or `packs_for` fails.
    pub fn run<'a>(
        &self,
        dir: &Path,
        library: &Library,
        mut packs_for: impl FnMut(&Case) -> Result<&'a [Pack], PackError>,
    ) -> Result<Vec<Outcome>, PackError> {
        let mut outcomes = Vec::with_capacity(self.cases.len());
        for case in &self.cases {
            let path: PathBuf = dir.join(&case.file);
            let text = fs::read_to_string(&path)
                .map_err(|error| PackError::new(path.display().to_string(), error.to_string()))?;
            let report = crate::check_with(&text, packs_for(case)?, library);
            outcomes.push(Outcome {
                file: case.file.clone(),
                expected: case.problems.iter().cloned().collect(),
                found: report.codes(),
            });
        }
        Ok(outcomes)
    }
}
