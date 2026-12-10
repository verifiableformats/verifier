//! Packs: reading them, pinning them and running their examples.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::cases::{Cases, Outcome};
use crate::expr::{Expr, RESERVED};
use crate::graph::Graph;
use crate::library::Library;
use crate::report::{self, PackRef};
use crate::rule::{Pattern, Rule, Selector, Strength, split_kind};
use crate::shape::Shape;

/// The schema of pack.json.
pub const PACK_SCHEMA: &str = include_str!("../schema/verifier-pack-0.schema.json");

/// The schema of rules.json.
pub const RULES_SCHEMA: &str = include_str!("../schema/verifier-rules-0.schema.json");

static PACK_SHAPE: LazyLock<Shape> = LazyLock::new(|| {
    Shape::new(&serde_json::from_str(PACK_SCHEMA).expect("the pack schema is JSON")).expect("the pack schema compiles")
});

static RULES_SHAPE: LazyLock<Shape> = LazyLock::new(|| {
    Shape::new(&serde_json::from_str(RULES_SCHEMA).expect("the rules schema is JSON"))
        .expect("the rules schema compiles")
});

const DEFAULT_PHASE: &str = "rules";

/// The id under which a check reports the criteria of a wish, and their only phase.
pub(crate) const CRITERIA: &str = "criteria";

/// Why a pack, or its examples, could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackError {
    /// The file of the pack the error is in.
    pub file: String,
    /// What is wrong.
    pub message: String,
}

impl PackError {
    pub(crate) fn new(file: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            file: file.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for PackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.file, self.message)
    }
}

impl std::error::Error for PackError {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    #[serde(rename = "$schema")]
    _schema: Option<String>,
    id: String,
    version: String,
    says: String,
    #[serde(default)]
    layer: Option<Layer>,
    #[serde(default)]
    source: Option<Source>,
    #[serde(default)]
    depends: BTreeMap<String, String>,
    #[serde(default)]
    uses: Option<UsesEntry>,
    #[serde(default)]
    shape: Option<ShapeEntry>,
    #[serde(default)]
    kinds: BTreeMap<String, String>,
    #[serde(default)]
    locate: Vec<LocateEntry>,
    #[serde(default)]
    phases: Option<Vec<String>>,
    #[serde(default)]
    values: Vec<ValueEntry>,
    #[serde(default)]
    graphs: Vec<GraphEntry>,
}

/// Where a pack stands among the packs of a format, from the lowest. A pack depends only on packs of its own layer
/// or a lower one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Layer {
    /// What every file of the format is made of.
    Core,
    /// How people see and use what is built.
    Interface,
    /// One area of work, such as food or booking.
    Domain,
    /// The laws and customs of one country.
    Country,
}

impl fmt::Display for Layer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Core => "core",
            Self::Interface => "interface",
            Self::Domain => "domain",
            Self::Country => "country",
        })
    }
}

/// The ids the engine reports under, which no pack may take.
const ENGINE_IDS: [&str; 2] = ["verifier", CRITERIA];

/// The work a pack's knowledge was written from.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    /// The repository of that work.
    pub repository: String,
    /// The commit of that repository.
    pub commit: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UsesEntry {
    at: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ShapeEntry {
    schema: Option<String>,
    code: Option<String>,
    says: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LocateEntry {
    #[serde(rename = "in")]
    within: Option<String>,
    at: String,
    kind: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ValueEntry {
    name: String,
    is: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GraphEntry {
    name: String,
    nodes: String,
    key: Option<String>,
    edges: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RuleEntry {
    id: String,
    strength: Strength,
    target: String,
    phase: Option<String>,
    check: String,
    says: String,
    origin: String,
}

/// The shape a pack checks: the whole file, the nodes of its kinds, or both, under one problem code.
#[derive(Debug)]
pub(crate) struct ShapeCheck {
    pub file: Option<Shape>,
    pub code: String,
    pub says: String,
}

/// A way to find the nodes of a kind: where to look, and the kind each node there is.
#[derive(Debug)]
pub(crate) struct Locator {
    /// Look only inside nodes already located as this kind.
    pub within: Option<String>,
    /// Where to look, from the file or from each node of `within`.
    pub at: Pattern,
    /// The kind of a node: `pack:Kind`, or null or the empty text for none.
    pub kind: Expr,
}

/// A pack of rules, read and compiled, pinned by its version and the digest of the files it was read from.
#[derive(Debug)]
pub struct Pack {
    id: String,
    version: String,
    says: String,
    layer: Option<Layer>,
    source: Option<Source>,
    sha256: String,
    pub(crate) depends: BTreeMap<String, String>,
    pub(crate) uses: Option<Pattern>,
    pub(crate) shape: Option<ShapeCheck>,
    pub(crate) kinds: BTreeMap<String, Shape>,
    pub(crate) locators: Vec<Locator>,
    pub(crate) phases: Vec<String>,
    pub(crate) values: Vec<(String, Expr)>,
    pub(crate) graphs: Vec<Graph>,
    rules: Vec<Rule>,
}

fn parse(file: &str, bytes: &[u8]) -> Result<Value, PackError> {
    serde_json::from_slice(bytes).map_err(|error| PackError::new(file, format!("not JSON: {error}")))
}

fn meets(file: &str, value: &Value, shape: &Shape) -> Result<(), PackError> {
    match shape.mismatches(value).first() {
        None => Ok(()),
        Some(mismatch) => Err(PackError::new(
            file,
            format!("at {:?}: {}", mismatch.location, mismatch.detail),
        )),
    }
}

fn compile(file: &str, what: &str, source: &str) -> Result<Expr, PackError> {
    Expr::compile(source).map_err(|error| PackError::new(file, format!("{what} does not compile: {error}")))
}

fn pattern(file: &str, what: &str, text: &str) -> Result<Pattern, PackError> {
    Pattern::parse(text).map_err(|error| PackError::new(file, format!("{what}: {error}")))
}

impl Pack {
    /// Reads a pack from its folder: pack.json, rules.json and the schemas pack.json names.
    ///
    /// # Errors
    ///
    /// When a file is missing, is not JSON, breaks its schema, or holds an expression that does not compile.
    pub fn load(dir: impl AsRef<Path>) -> Result<Self, PackError> {
        let dir = dir.as_ref();
        let read = |name: &str| {
            fs::read(dir.join(name))
                .map_err(|error| PackError::new(dir.join(name).display().to_string(), error.to_string()))
        };
        let mut files = BTreeMap::new();
        let manifest = read("pack.json")?;
        let value = parse("pack.json", &manifest)?;
        files.insert("pack.json".to_owned(), manifest);
        files.insert("rules.json".to_owned(), read("rules.json")?);
        let schemas = value
            .pointer("/shape/schema")
            .into_iter()
            .chain(
                value
                    .get("kinds")
                    .and_then(Value::as_object)
                    .into_iter()
                    .flat_map(|kinds| kinds.values()),
            )
            .filter_map(Value::as_str);
        for schema in schemas {
            if safe_path(schema) && !files.contains_key(schema) {
                files.insert(schema.to_owned(), read(schema)?);
            }
        }
        Self::from_files(&files)
    }

    /// Reads a pack from its files, each by its path inside the pack's folder.
    ///
    /// # Errors
    ///
    /// When a file is missing, is not JSON, breaks its schema, or holds an expression that does not compile.
    pub fn from_files(files: &BTreeMap<String, Vec<u8>>) -> Result<Self, PackError> {
        let file = |name: &str| {
            files
                .get(name)
                .ok_or_else(|| PackError::new(name, "the pack has no such file"))
        };
        let manifest = read_manifest(file("pack.json")?)?;
        let rules_value = parse("rules.json", file("rules.json")?)?;
        meets("rules.json", &rules_value, &RULES_SHAPE)?;
        let entries: Vec<RuleEntry> =
            serde_json::from_value(rules_value).map_err(|error| PackError::new("rules.json", error.to_string()))?;

        let mut read: BTreeSet<&str> = BTreeSet::from(["pack.json", "rules.json"]);
        let file_shape = match manifest.shape.as_ref().and_then(|entry| entry.schema.as_deref()) {
            None => None,
            Some(path) => {
                read.insert(path);
                Some(schema(path, files)?)
            }
        };
        let mut kinds = BTreeMap::new();
        for (name, path) in &manifest.kinds {
            read.insert(path);
            kinds.insert(name.clone(), schema(path, files)?);
        }
        let shape = (manifest.shape.is_some() || !kinds.is_empty()).then(|| ShapeCheck {
            file: file_shape,
            code: manifest
                .shape
                .as_ref()
                .and_then(|entry| entry.code.clone())
                .unwrap_or_else(|| format!("{}.shape", manifest.id)),
            says: manifest
                .shape
                .as_ref()
                .and_then(|entry| entry.says.clone())
                .unwrap_or_else(|| format!("The file does not have the shape the {} pack requires.", manifest.id)),
        });
        let uses = manifest
            .uses
            .as_ref()
            .map(|entry| {
                let at = pattern("pack.json", "uses", &entry.at)?;
                if at.is_plain() {
                    Ok(at)
                } else {
                    Err(PackError::new("pack.json", "uses points at one place, without *"))
                }
            })
            .transpose()?;
        let known = |text: &str, what: &str| known_kind(&manifest, text, what);
        let mut locators = Vec::with_capacity(manifest.locate.len());
        for (at, entry) in manifest.locate.iter().enumerate() {
            let what = format!("the locator {at}");
            if let Some(within) = &entry.within {
                known(within, &what)?;
            }
            locators.push(Locator {
                within: entry.within.clone(),
                at: pattern("pack.json", &what, &entry.at)?,
                kind: compile("pack.json", &what, &entry.kind)?,
            });
        }
        let phases = manifest
            .phases
            .clone()
            .unwrap_or_else(|| vec![DEFAULT_PHASE.to_owned()]);
        let (values, graphs) = values_and_graphs(&manifest)?;
        let rules = compile_rules(entries, &phases)?;
        check_rules(&manifest, &rules)?;
        check_codes(&manifest.id, shape.as_ref().map(|shape| shape.code.as_str()), &rules)?;

        let mut digest = Sha256::new();
        for name in read {
            let bytes = &files[name];
            digest.update(name.as_bytes());
            digest.update([0]);
            digest.update((bytes.len() as u64).to_be_bytes());
            digest.update(bytes);
        }

        Ok(Self {
            id: manifest.id,
            version: manifest.version,
            says: manifest.says,
            layer: manifest.layer,
            source: manifest.source,
            sha256: report::hex(&digest.finalize()),
            depends: manifest.depends,
            uses,
            shape,
            kinds,
            locators,
            phases,
            values,
            graphs,
            rules,
        })
    }

    /// A pack made of the rules of a criteria file: every rule a desire, in one phase, reading the values and graphs
    /// of the packs of the check.
    pub(crate) fn criteria(bytes: &[u8]) -> Result<Self, PackError> {
        let value = parse("criteria", bytes)?;
        meets("criteria", &value, &RULES_SHAPE)?;
        let entries: Vec<RuleEntry> =
            serde_json::from_value(value).map_err(|error| PackError::new("criteria", error.to_string()))?;
        if let Some(entry) = entries.iter().find(|entry| entry.strength != Strength::Desire) {
            return Err(PackError::new(
                "criteria",
                format!(
                    "the rule {} is {}, but every criterion is a desire",
                    entry.id, entry.strength
                ),
            ));
        }
        let phases = vec![CRITERIA.to_owned()];
        let rules = compile_rules(entries, &phases).map_err(|error| PackError::new("criteria", error.message))?;
        Ok(Self {
            id: CRITERIA.to_owned(),
            version: "0.0.0".to_owned(),
            says: "The criteria of the wish the person approved.".to_owned(),
            layer: None,
            source: None,
            sha256: report::hex(&Sha256::digest(bytes)),
            depends: BTreeMap::new(),
            uses: None,
            shape: None,
            kinds: BTreeMap::new(),
            locators: Vec::new(),
            phases,
            values: Vec::new(),
            graphs: Vec::new(),
            rules,
        })
    }

    /// The pack's id.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The pack's version.
    pub fn version(&self) -> &str {
        &self.version
    }

    /// What the pack checks, in one plain sentence.
    pub fn says(&self) -> &str {
        &self.says
    }

    /// The pack's layer, when it says one.
    pub fn layer(&self) -> Option<Layer> {
        self.layer
    }

    /// The work the pack's knowledge was written from, when it names one.
    pub fn source(&self) -> Option<&Source> {
        self.source.as_ref()
    }

    /// The SHA-256 digest of the files the pack was read from.
    pub fn sha256(&self) -> &str {
        &self.sha256
    }

    /// The pack's rules, in the order of its rules file.
    pub fn rules(&self) -> &[Rule] {
        &self.rules
    }

    /// The packs this pack depends on: each id with the exact version.
    pub fn depends(&self) -> &BTreeMap<String, String> {
        &self.depends
    }

    /// The names of the pack's kinds, without the pack id.
    pub fn kinds(&self) -> impl Iterator<Item = &str> {
        self.kinds.keys().map(String::as_str)
    }

    /// The pack's shape code and its sentence, when the pack checks shape.
    pub fn shape_code(&self) -> Option<(&str, &str)> {
        self.shape
            .as_ref()
            .map(|shape| (shape.code.as_str(), shape.says.as_str()))
    }

    /// The pack as a report names it.
    pub fn reference(&self) -> PackRef {
        PackRef {
            id: self.id.clone(),
            version: self.version.clone(),
            sha256: self.sha256.clone(),
        }
    }

    /// The names the pack's rules read besides the engine's own: its values and graphs.
    pub(crate) fn names(&self) -> impl Iterator<Item = &str> {
        self.values
            .iter()
            .map(|(name, _)| name.as_str())
            .chain(self.graphs.iter().map(|graph| graph.name.as_str()))
    }

    /// The kinds of other packs that the pack's rules and locators name.
    pub(crate) fn foreign_kinds(&self) -> BTreeSet<&str> {
        let rules = self.rules.iter().filter_map(|rule| match &rule.selector {
            Selector::Kind(kind) => Some(kind.as_str()),
            Selector::Pattern(_) => None,
        });
        let locators = self.locators.iter().filter_map(|locator| locator.within.as_deref());
        rules
            .chain(locators)
            .filter(|kind| split_kind(kind).is_some_and(|(pack, _)| pack != self.id))
            .collect()
    }

    /// Runs the pack's own examples: every case of `examples/cases.json` in the pack's folder `dir`, finding the
    /// packs the examples use, and the packs those depend on, in `library`. A file under `examples/pass` must pass;
    /// a file under `examples/fail` must have exactly the problem codes its case lists. Every file under those two
    /// folders must have a case.
    ///
    /// # Errors
    ///
    /// When the cases cannot be read, or a file is missing, in the wrong folder or without a case.
    pub fn test(&self, dir: impl AsRef<Path>, library: &Library) -> Result<Vec<Outcome>, PackError> {
        let examples = dir.as_ref().join("examples");
        let cases = Cases::load(examples.join("cases.json"))?;
        let mut listed = BTreeSet::new();
        for case in &cases.cases {
            let folder = if case.valid { "pass/" } else { "fail/" };
            if !case.file.starts_with(folder) {
                return Err(PackError::new(
                    "examples/cases.json",
                    format!("{} is not under {folder}", case.file),
                ));
            }
            listed.insert(case.file.clone());
        }
        for folder in ["pass", "fail"] {
            let Ok(entries) = fs::read_dir(examples.join(folder)) else {
                continue;
            };
            for entry in entries {
                let entry = entry.map_err(|error| PackError::new(folder, error.to_string()))?;
                let name = format!("{folder}/{}", entry.file_name().to_string_lossy());
                if !listed.contains(&name) {
                    return Err(PackError::new("examples/cases.json", format!("{name} has no case")));
                }
            }
        }
        cases.run(&examples, library, |_| Ok(std::slice::from_ref(self)))
    }
}

/// A pack holds no desire, and its rules target only kinds it knows.
fn check_rules(manifest: &Manifest, rules: &[Rule]) -> Result<(), PackError> {
    for rule in rules {
        if rule.strength == Strength::Desire {
            return Err(PackError::new(
                "rules.json",
                format!("the rule {} is a desire, which only a criteria file holds", rule.id),
            ));
        }
        if let Selector::Kind(kind) = &rule.selector {
            known_kind(manifest, kind, &format!("the rule {}", rule.id))
                .map_err(|error| PackError::new("rules.json", error.message))?;
        }
    }
    Ok(())
}

/// The manifest of a pack, when it meets the pack schema and takes no id of the engine's.
fn read_manifest(bytes: &[u8]) -> Result<Manifest, PackError> {
    let value = parse("pack.json", bytes)?;
    meets("pack.json", &value, &PACK_SHAPE)?;
    let manifest: Manifest =
        serde_json::from_value(value).map_err(|error| PackError::new("pack.json", error.to_string()))?;
    if ENGINE_IDS.contains(&manifest.id.as_str()) {
        return Err(PackError::new(
            "pack.json",
            format!("the id {} is kept for the engine", manifest.id),
        ));
    }
    Ok(manifest)
}

/// Every code of a community pack, whose id names its publisher, starts with the id and a dot, so that no two packs
/// of different publishers can share a code.
fn check_codes(id: &str, shape: Option<&str>, rules: &[Rule]) -> Result<(), PackError> {
    if !id.contains('.') {
        return Ok(());
    }
    let prefix = format!("{id}.");
    let shape = shape.map(|code| ("pack.json", code));
    let rules = rules.iter().map(|rule| ("rules.json", rule.id.as_str()));
    match shape
        .into_iter()
        .chain(rules)
        .find(|(_, code)| !code.starts_with(&prefix))
    {
        None => Ok(()),
        Some((file, code)) => Err(PackError::new(
            file,
            format!("the code {code} does not start with {prefix}, as every code of a community pack does"),
        )),
    }
}

/// A kind a pack names must be one of its own or belong to a pack it depends on.
fn known_kind(manifest: &Manifest, text: &str, what: &str) -> Result<(), PackError> {
    let Some((pack, name)) = split_kind(text) else {
        return Err(PackError::new("pack.json", format!("{what}: {text:?} is not a kind")));
    };
    if pack == manifest.id {
        if manifest.kinds.contains_key(name) {
            return Ok(());
        }
        return Err(PackError::new(
            "pack.json",
            format!("{what} names the kind {text}, which the pack does not declare"),
        ));
    }
    if manifest.depends.contains_key(pack) {
        return Ok(());
    }
    Err(PackError::new(
        "pack.json",
        format!("{what} names the kind {text}, of a pack this one does not depend on"),
    ))
}

fn schema(path: &str, files: &BTreeMap<String, Vec<u8>>) -> Result<Shape, PackError> {
    if !safe_path(path) {
        return Err(PackError::new(
            "pack.json",
            format!("the schema {path:?} is outside the pack"),
        ));
    }
    let bytes = files
        .get(path)
        .ok_or_else(|| PackError::new(path, "the pack has no such file"))?;
    Shape::new(&parse(path, bytes)?).map_err(|error| PackError::new(path, error))
}

type Values = Vec<(String, Expr)>;

fn values_and_graphs(manifest: &Manifest) -> Result<(Values, Vec<Graph>), PackError> {
    let mut names: BTreeSet<&str> = RESERVED.into_iter().collect();
    let mut values = Vec::new();
    for entry in &manifest.values {
        if !names.insert(&entry.name) {
            return Err(PackError::new(
                "pack.json",
                format!("the name {:?} is taken", entry.name),
            ));
        }
        values.push((
            entry.name.clone(),
            compile("pack.json", &format!("the value {}", entry.name), &entry.is)?,
        ));
    }
    let mut graphs = Vec::new();
    for entry in &manifest.graphs {
        if !names.insert(&entry.name) {
            return Err(PackError::new(
                "pack.json",
                format!("the name {:?} is taken", entry.name),
            ));
        }
        let what = format!("the graph {}", entry.name);
        graphs.push(Graph {
            name: entry.name.clone(),
            nodes: pattern("pack.json", &what, &entry.nodes)?,
            key: entry
                .key
                .as_deref()
                .map(|key| compile("pack.json", &what, key))
                .transpose()?,
            edges: compile("pack.json", &what, &entry.edges)?,
        });
    }
    Ok((values, graphs))
}

fn compile_rules(entries: Vec<RuleEntry>, phases: &[String]) -> Result<Vec<Rule>, PackError> {
    let mut ids = BTreeSet::new();
    let mut rules = Vec::with_capacity(entries.len());
    for entry in entries {
        if !ids.insert(entry.id.clone()) {
            return Err(PackError::new(
                "rules.json",
                format!("two rules have the id {}", entry.id),
            ));
        }
        let phase = entry.phase.unwrap_or_else(|| phases[0].clone());
        let Some(phase_index) = phases.iter().position(|name| *name == phase) else {
            return Err(PackError::new(
                "rules.json",
                format!(
                    "the rule {} is in the phase {phase}, which the pack does not name",
                    entry.id
                ),
            ));
        };
        let what = format!("the rule {}", entry.id);
        rules.push(Rule {
            selector: Selector::parse(&entry.target)
                .map_err(|error| PackError::new("rules.json", format!("{what}: {error}")))?,
            check: compile("rules.json", &what, &entry.check)?,
            id: entry.id,
            strength: entry.strength,
            target: entry.target,
            phase,
            phase_index,
            says: entry.says,
            origin: entry.origin,
        });
    }
    Ok(rules)
}

/// Whether a path stays inside a pack's folder.
fn safe_path(path: &str) -> bool {
    !path.is_empty()
        && path
            .split('/')
            .all(|segment| !segment.is_empty() && !segment.starts_with('.'))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn files(pack: &Value, rules: &Value) -> BTreeMap<String, Vec<u8>> {
        BTreeMap::from([
            ("pack.json".to_owned(), pack.to_string().into_bytes()),
            ("rules.json".to_owned(), rules.to_string().into_bytes()),
            ("file.schema.json".to_owned(), b"{\"type\": \"object\"}".to_vec()),
        ])
    }

    fn rule(id: &str) -> Value {
        json!({"id": id, "strength": "craft", "target": "", "check": "true", "says": "x", "origin": "test"})
    }

    fn error(pack: &Value, rules: &Value) -> String {
        Pack::from_files(&files(pack, rules)).unwrap_err().to_string()
    }

    #[test]
    fn a_publisher_prefixes_a_community_pack_and_every_code_of_it() {
        let pack =
            json!({"id": "maria.sushi", "version": "0.1.0", "says": "x", "shape": {"schema": "file.schema.json"}});
        let loaded = Pack::from_files(&files(&pack, &json!([rule("maria.sushi.roll.rice")]))).unwrap();
        assert_eq!(loaded.id(), "maria.sushi");
        assert_eq!(
            loaded.shape_code(),
            Some((
                "maria.sushi.shape",
                "The file does not have the shape the maria.sushi pack requires."
            ))
        );
        assert_eq!(
            error(&pack, &json!([rule("sushi.roll.rice")])),
            "rules.json: the code sushi.roll.rice does not start with maria.sushi., as every code of a community pack does"
        );
        let coded = json!({"id": "maria.sushi", "version": "0.1.0", "says": "x",
                           "shape": {"schema": "file.schema.json", "code": "sushi.shape"}});
        assert!(error(&coded, &json!([])).contains("the code sushi.shape does not start with maria.sushi."));
        let official = json!({"id": "food", "version": "0.1.0", "says": "x"});
        assert!(Pack::from_files(&files(&official, &json!([rule("menu.price")]))).is_ok());
        for id in ["a.b.c", "maria.", ".sushi", "Maria.sushi", "maria.2sushi"] {
            let bad = json!({"id": id, "version": "0.1.0", "says": "x"});
            assert!(error(&bad, &json!([])).starts_with("pack.json: "), "{id}");
        }
    }

    #[test]
    fn the_engine_keeps_its_own_pack_ids() {
        for id in ["verifier", "criteria"] {
            let pack = json!({"id": id, "version": "0.1.0", "says": "x"});
            assert_eq!(
                error(&pack, &json!([])),
                format!("pack.json: the id {id} is kept for the engine")
            );
        }
    }

    #[test]
    fn a_pack_may_say_its_layer() {
        let pack = json!({"id": "food", "version": "0.1.0", "says": "x", "layer": "domain"});
        assert_eq!(
            Pack::from_files(&files(&pack, &json!([]))).unwrap().layer(),
            Some(Layer::Domain)
        );
        let none = json!({"id": "food", "version": "0.1.0", "says": "x"});
        assert_eq!(Pack::from_files(&files(&none, &json!([]))).unwrap().layer(), None);
        let bad = json!({"id": "food", "version": "0.1.0", "says": "x", "layer": "app"});
        assert!(error(&bad, &json!([])).starts_with("pack.json: "));
        assert!(Layer::Core < Layer::Interface && Layer::Interface < Layer::Domain && Layer::Domain < Layer::Country);
    }

    #[test]
    fn a_pack_is_pinned_by_the_files_it_reads() {
        let pack = json!({"id": "p", "version": "0.1.0", "says": "x", "shape": {"schema": "file.schema.json"}});
        let first = Pack::from_files(&files(&pack, &json!([rule("p.a")]))).unwrap();
        let second = Pack::from_files(&files(&pack, &json!([rule("p.b")]))).unwrap();
        assert_eq!(first.sha256().len(), 64);
        assert_ne!(first.sha256(), second.sha256());
        assert_eq!(first.shape_code().unwrap().0, "p.shape");
    }

    #[test]
    fn a_pack_that_breaks_its_schema_is_refused() {
        assert!(error(&json!({"id": "P", "version": "0.1.0", "says": "x"}), &json!([])).starts_with("pack.json: "));
        assert!(error(&json!({"id": "p", "version": "1", "says": "x"}), &json!([])).starts_with("pack.json: "));
        let unknown = json!({"id": "p", "version": "0.1.0", "says": "x", "links": {}});
        assert!(error(&unknown, &json!([])).starts_with("pack.json: "));
        let mut no_origin = rule("p.a");
        no_origin.as_object_mut().unwrap().remove("origin");
        assert!(
            error(
                &json!({"id": "p", "version": "0.1.0", "says": "x"}),
                &json!([no_origin])
            )
            .starts_with("rules.json: ")
        );
    }

    #[test]
    fn rules_need_unique_ids_known_phases_and_checks_that_compile() {
        let pack = json!({"id": "p", "version": "0.1.0", "says": "x"});
        assert_eq!(
            error(&pack, &json!([rule("p.a"), rule("p.a")])),
            "rules.json: two rules have the id p.a"
        );
        let mut phased = rule("p.a");
        phased["phase"] = json!("later");
        assert!(error(&pack, &json!([phased])).contains("the phase later, which the pack does not name"));
        let mut broken = rule("p.a");
        broken["check"] = json!("self.x >");
        assert!(error(&pack, &json!([broken])).starts_with("rules.json: the rule p.a does not compile"));
    }

    #[test]
    fn values_and_graphs_need_free_names() {
        let reserved = json!({"id": "p", "version": "0.1.0", "says": "x", "values": [{"name": "root", "is": "1"}]});
        assert_eq!(error(&reserved, &json!([])), "pack.json: the name \"root\" is taken");
        let kinds = json!({"id": "p", "version": "0.1.0", "says": "x", "values": [{"name": "kinds", "is": "1"}]});
        assert_eq!(error(&kinds, &json!([])), "pack.json: the name \"kinds\" is taken");
        let twice = json!({"id": "p", "version": "0.1.0", "says": "x", "values": [{"name": "a", "is": "1"}],
            "graphs": [{"name": "a", "nodes": "/n/*", "edges": "[]"}]});
        assert_eq!(error(&twice, &json!([])), "pack.json: the name \"a\" is taken");
    }

    #[test]
    fn a_pack_names_only_its_own_kinds_and_those_of_the_packs_it_depends_on() {
        let pack = json!({"id": "p", "version": "0.1.0", "says": "x", "depends": {"core": "0.1.0"},
            "kinds": {"Item": "file.schema.json"},
            "locate": [{"in": "p:Item", "at": "/parts/*", "kind": "'core:Part'"}]});
        let mut own = rule("p.item");
        own["target"] = json!("p:Item");
        let mut theirs = rule("p.part");
        theirs["target"] = json!("core:Part");
        let loaded = Pack::from_files(&files(&pack, &json!([own, theirs]))).unwrap();
        assert_eq!(loaded.kinds().collect::<Vec<_>>(), ["Item"]);
        assert_eq!(loaded.shape_code().unwrap().0, "p.shape");
        assert_eq!(loaded.foreign_kinds().into_iter().collect::<Vec<_>>(), ["core:Part"]);

        let mut unknown = rule("p.a");
        unknown["target"] = json!("p:Other");
        assert_eq!(
            error(&pack, &json!([unknown])),
            "rules.json: the rule p.a names the kind p:Other, which the pack does not declare"
        );
        let mut stranger = rule("p.a");
        stranger["target"] = json!("food:Dish");
        assert_eq!(
            error(&pack, &json!([stranger])),
            "rules.json: the rule p.a names the kind food:Dish, of a pack this one does not depend on"
        );
        let mut inside = pack.clone();
        inside["locate"][0]["in"] = json!("food:Dish");
        assert!(error(&inside, &json!([])).contains("the locator 0 names the kind food:Dish"));
    }

    #[test]
    fn a_pack_holds_no_desire_and_criteria_hold_only_desires() {
        let pack = json!({"id": "p", "version": "0.1.0", "says": "x"});
        let mut wish = rule("p.a");
        wish["strength"] = json!("desire");
        assert_eq!(
            error(&pack, &json!([wish.clone()])),
            "rules.json: the rule p.a is a desire, which only a criteria file holds"
        );
        let criteria = Pack::criteria(json!([wish]).to_string().as_bytes()).unwrap();
        assert_eq!(criteria.id(), CRITERIA);
        assert_eq!(criteria.rules()[0].phase, CRITERIA);
        let craft = Pack::criteria(json!([rule("wish.a")]).to_string().as_bytes()).unwrap_err();
        assert_eq!(
            craft.to_string(),
            "criteria: the rule wish.a is craft, but every criterion is a desire"
        );
    }

    #[test]
    fn uses_points_at_one_place() {
        let pack = json!({"id": "p", "version": "0.1.0", "says": "x", "uses": {"at": "/uses/*"}});
        assert_eq!(
            error(&pack, &json!([])),
            "pack.json: uses points at one place, without *"
        );
    }

    #[test]
    fn the_digest_covers_kind_schemas() {
        let pack = json!({"id": "p", "version": "0.1.0", "says": "x", "kinds": {"Item": "file.schema.json"}});
        let mut changed = files(&pack, &json!([]));
        let first = Pack::from_files(&changed).unwrap();
        changed.insert("file.schema.json".to_owned(), b"{\"type\": \"array\"}".to_vec());
        assert_ne!(first.sha256(), Pack::from_files(&changed).unwrap().sha256());
    }

    #[test]
    fn a_schema_outside_the_pack_is_refused() {
        assert!(!safe_path("../other/file.schema.json"));
        assert!(!safe_path("/etc/file.json"));
        assert!(!safe_path("kinds/.hidden.json"));
        assert!(safe_path("kinds/MenuItem.schema.json"));
        let outside = json!({"id": "p", "version": "0.1.0", "says": "x", "shape": {"schema": "../file.schema.json"}});
        assert!(error(&outside, &json!([])).starts_with("pack.json: "));
    }
}
