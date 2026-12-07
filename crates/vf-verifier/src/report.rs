//! What a check found: problems, the packs that found them, and the report in JSON, SARIF 2.1.0 or plain words.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::rule::Strength;

/// The code of a problem the engine itself reports when a rule, a value or a graph cannot be evaluated.
pub const EXPRESSION: &str = "verifier.expression";

/// The code of a problem the engine reports when a file is not JSON and no pack checks its shape.
pub const JSON: &str = "verifier.json";

/// The code of a problem the engine reports when a pack the check needs is missing or does not fit with the others:
/// not in the library, two versions of one pack, a shared problem code, a name clash or a loop of dependencies.
pub const PACK: &str = "verifier.pack";

/// The code of a problem the engine reports when the file gives a node a kind that no pack in use declares.
pub const KIND: &str = "verifier.kind";

/// One thing a check found wrong.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Problem {
    /// The problem code: the id of the rule that found it, a pack's shape code, or a code of the engine.
    pub code: String,
    /// The id of the pack that found it.
    pub pack: String,
    /// The strength of the rule; none for a problem of the engine.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strength: Option<Strength>,
    /// Where it is, as a JSON Pointer; the empty text is the whole file.
    pub location: String,
    /// What is wrong, in one plain sentence.
    pub says: String,
    /// More about it, when there is more to say.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// A pack a check used, pinned by version and digest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PackRef {
    /// The pack's id.
    pub id: String,
    /// The pack's version.
    pub version: String,
    /// The SHA-256 digest of the files the engine read from the pack.
    pub sha256: String,
}

/// The result of checking one file. The same file and the same packs always give the same report.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Report {
    /// The version of the engine that made the report.
    pub verifier: String,
    /// The SHA-256 digest of the file checked.
    pub sha256: String,
    /// The packs used, in the order given.
    pub packs: Vec<PackRef>,
    /// Whether the file passes: no problem.
    pub passed: bool,
    /// Every problem, in the order found.
    pub problems: Vec<Problem>,
}

impl Report {
    pub(crate) fn new(text: &str, packs: Vec<PackRef>, problems: Vec<Problem>) -> Self {
        Self {
            verifier: env!("CARGO_PKG_VERSION").to_owned(),
            sha256: hex(&Sha256::digest(text.as_bytes())),
            packs,
            passed: problems.is_empty(),
            problems,
        }
    }

    /// The codes of every problem, without repeats.
    pub fn codes(&self) -> BTreeSet<String> {
        self.problems.iter().map(|problem| problem.code.clone()).collect()
    }

    /// The report as pretty-printed JSON.
    ///
    /// # Panics
    ///
    /// Never: a report has only texts, numbers and lists.
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("a report serializes")
    }

    /// The report in plain words, naming the file as `name`.
    pub fn to_text(&self, name: &str) -> String {
        let packs: Vec<String> = self
            .packs
            .iter()
            .map(|pack| format!("{}@{}", pack.id, pack.version))
            .collect();
        let mut text = if self.passed {
            format!("{name}: passes ({})\n", packs.join(", "))
        } else {
            let count = self.problems.len();
            format!(
                "{name}: {count} problem{} ({})\n",
                if count == 1 { "" } else { "s" },
                packs.join(", ")
            )
        };
        for problem in &self.problems {
            let at = if problem.location.is_empty() {
                "the whole file"
            } else {
                &problem.location
            };
            let _ = write!(text, "  {} at {at}: {}", problem.code, problem.says);
            if let Some(detail) = &problem.detail {
                let _ = write!(text, " ({detail})");
            }
            text.push('\n');
        }
        text
    }
}

/// A SARIF 2.1.0 log of reports, each with the URI of the file it is about, as one run of the verifier.
pub fn sarif(reports: &[(&str, &Report)]) -> Value {
    let mut rules: BTreeMap<(String, String), &Problem> = BTreeMap::new();
    for (_, report) in reports {
        for problem in &report.problems {
            rules
                .entry((problem.pack.clone(), problem.code.clone()))
                .or_insert(problem);
        }
    }
    let indexes: BTreeMap<&(String, String), usize> = rules.keys().enumerate().map(|(at, key)| (key, at)).collect();
    let descriptors: Vec<Value> = rules
        .values()
        .map(|problem| {
            let mut properties = json!({ "pack": problem.pack });
            if let Some(strength) = problem.strength {
                properties["strength"] = json!(strength);
            }
            json!({
                "id": problem.code,
                "shortDescription": { "text": problem.says },
                "properties": properties,
            })
        })
        .collect();
    let artifacts: Vec<Value> = reports
        .iter()
        .map(|(uri, report)| json!({ "location": { "uri": uri }, "hashes": { "sha-256": report.sha256 } }))
        .collect();
    let mut results = Vec::new();
    for (at, (uri, report)) in reports.iter().enumerate() {
        for problem in &report.problems {
            let mut message = problem.says.clone();
            if let Some(detail) = &problem.detail {
                let _ = write!(message, " ({detail})");
            }
            let mut properties = json!({ "pack": problem.pack });
            if let Some(strength) = problem.strength {
                properties["strength"] = json!(strength);
            }
            results.push(json!({
                "ruleId": problem.code,
                "ruleIndex": indexes[&(problem.pack.clone(), problem.code.clone())],
                "level": "error",
                "message": { "text": message },
                "locations": [{
                    "physicalLocation": { "artifactLocation": { "uri": uri, "index": at } },
                    "logicalLocations": [{ "fullyQualifiedName": problem.location, "kind": "element" }],
                }],
                "properties": properties,
            }));
        }
    }
    let packs: BTreeMap<String, &PackRef> = reports
        .iter()
        .flat_map(|(_, report)| &report.packs)
        .map(|pack| (format!("{}@{}", pack.id, pack.version), pack))
        .collect();
    json!({
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": {
                "driver": {
                    "name": "verify",
                    "informationUri": "https://verifiableformats.org/verifier",
                    "version": env!("CARGO_PKG_VERSION"),
                    "rules": descriptors,
                }
            },
            "artifacts": artifacts,
            "results": results,
            "properties": { "packs": packs.into_values().collect::<Vec<_>>() },
        }]
    })
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut text, byte| {
            let _ = write!(text, "{byte:02x}");
            text
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(problems: Vec<Problem>) -> Report {
        let packs = vec![PackRef {
            id: "food".into(),
            version: "0.1.0".into(),
            sha256: "ab".into(),
        }];
        Report::new("{}", packs, problems)
    }

    fn problem(code: &str, location: &str) -> Problem {
        Problem {
            code: code.into(),
            pack: "food".into(),
            strength: Some(Strength::Craft),
            location: location.into(),
            says: "An item costs nothing.".into(),
            detail: None,
        }
    }

    #[test]
    fn a_report_without_problems_passes() {
        let passed = report(vec![]);
        assert!(passed.passed);
        assert_eq!(
            passed.sha256,
            "44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a"
        );
        assert_eq!(passed.to_text("menu.json"), "menu.json: passes (food@0.1.0)\n");
    }

    #[test]
    fn plain_words_name_each_problem_and_where() {
        let failed = report(vec![
            problem("food.item.price", "/items/1"),
            problem("food.item.price", ""),
        ]);
        assert!(!failed.passed);
        assert_eq!(
            failed.to_text("menu.json"),
            "menu.json: 2 problems (food@0.1.0)\n  food.item.price at /items/1: An item costs nothing.\n  \
             food.item.price at the whole file: An item costs nothing.\n"
        );
    }

    #[test]
    fn sarif_has_one_rule_per_code_and_one_result_per_problem() {
        let failed = report(vec![
            problem("food.item.price", "/items/1"),
            problem("food.item.price", "/items/2"),
        ]);
        let log = sarif(&[("menu.json", &failed)]);
        assert_eq!(log["version"], "2.1.0");
        let run = &log["runs"][0];
        assert_eq!(run["tool"]["driver"]["rules"].as_array().unwrap().len(), 1);
        assert_eq!(run["results"].as_array().unwrap().len(), 2);
        assert_eq!(
            run["results"][1]["locations"][0]["logicalLocations"][0]["fullyQualifiedName"],
            "/items/2"
        );
        assert_eq!(run["results"][0]["properties"]["strength"], "craft");
        assert_eq!(run["artifacts"][0]["hashes"]["sha-256"], failed.sha256);
    }
}
