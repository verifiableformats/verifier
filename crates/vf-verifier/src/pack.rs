//! Packs: reading them, pinning them, checking a file with them and running their examples.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use cel::Value as CelValue;
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::expr::{self, Expr, RESERVED, to_cel};
use crate::graph::Graph;
use crate::report::{self, PackRef, Problem};
use crate::rule::{Pattern, Rule, Strength};
use crate::shape::Shape;

/// The schema of pack.json.
pub const PACK_SCHEMA: &str = include_str!("../schema/pack.schema.json");

/// The schema of rules.json.
pub const RULES_SCHEMA: &str = include_str!("../schema/rules.schema.json");

static PACK_SHAPE: LazyLock<Shape> = LazyLock::new(|| {
    Shape::new(&serde_json::from_str(PACK_SCHEMA).expect("the pack schema is JSON")).expect("the pack schema compiles")
});

static RULES_SHAPE: LazyLock<Shape> = LazyLock::new(|| {
    Shape::new(&serde_json::from_str(RULES_SCHEMA).expect("the rules schema is JSON"))
        .expect("the rules schema compiles")
});

const DEFAULT_PHASE: &str = "rules";

/// Why a pack, or its examples, could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackError {
    /// The file of the pack the error is in.
    pub file: String,
    /// What is wrong.
    pub message: String,
}

impl PackError {
    fn new(file: impl Into<String>, message: impl Into<String>) -> Self {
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
    source: Option<Source>,
    #[serde(default)]
    shape: Option<ShapeEntry>,
    #[serde(default)]
    phases: Option<Vec<String>>,
    #[serde(default)]
    values: Vec<ValueEntry>,
    #[serde(default)]
    graphs: Vec<GraphEntry>,
}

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
struct ShapeEntry {
    schema: String,
    code: Option<String>,
    says: Option<String>,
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

#[derive(Debug)]
struct ShapeCheck {
    shape: Shape,
    code: String,
    says: String,
}

/// A pack of rules, read and compiled, pinned by its version and the digest of the files it was read from.
#[derive(Debug)]
pub struct Pack {
    id: String,
    version: String,
    says: String,
    source: Option<Source>,
    sha256: String,
    shape: Option<ShapeCheck>,
    phases: Vec<String>,
    values: Vec<(String, Expr)>,
    graphs: Vec<Graph>,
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
    /// Reads a pack from its folder: pack.json, rules.json and the schema pack.json names.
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
        if let Some(schema) = value.pointer("/shape/schema").and_then(Value::as_str) {
            if safe_path(schema) {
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
        let manifest_value = parse("pack.json", file("pack.json")?)?;
        meets("pack.json", &manifest_value, &PACK_SHAPE)?;
        let manifest: Manifest =
            serde_json::from_value(manifest_value).map_err(|error| PackError::new("pack.json", error.to_string()))?;
        let rules_value = parse("rules.json", file("rules.json")?)?;
        meets("rules.json", &rules_value, &RULES_SHAPE)?;
        let entries: Vec<RuleEntry> =
            serde_json::from_value(rules_value).map_err(|error| PackError::new("rules.json", error.to_string()))?;

        let mut read = vec!["pack.json", "rules.json"];
        let shape = match &manifest.shape {
            None => None,
            Some(entry) => {
                read.push(&entry.schema);
                Some(shape_check(&manifest.id, entry, file(&entry.schema)?)?)
            }
        };
        let phases = manifest
            .phases
            .clone()
            .unwrap_or_else(|| vec![DEFAULT_PHASE.to_owned()]);
        let (values, graphs) = values_and_graphs(&manifest)?;
        let rules = compile_rules(entries, &phases)?;

        let mut digest = Sha256::new();
        read.sort_unstable();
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
            source: manifest.source,
            sha256: report::hex(&digest.finalize()),
            shape,
            phases,
            values,
            graphs,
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

    fn problem(
        &self,
        code: &str,
        strength: Option<Strength>,
        location: &str,
        says: &str,
        detail: Option<String>,
    ) -> Problem {
        Problem {
            code: code.to_owned(),
            pack: self.id.clone(),
            strength,
            location: location.to_owned(),
            says: says.to_owned(),
            detail,
        }
    }

    fn expression_problem(&self, location: &str, detail: String) -> Problem {
        self.problem(
            report::EXPRESSION,
            None,
            location,
            "A rule of the pack could not be evaluated.",
            Some(detail),
        )
    }

    /// The problems this pack finds in a parsed file: its shape first, then each phase in order, each phase only
    /// when the shape and every earlier phase found nothing.
    pub(crate) fn find(&self, parsed: &Result<Value, String>) -> Vec<Problem> {
        let root = match (parsed, &self.shape) {
            (Err(error), Some(shape)) => {
                return vec![self.problem(&shape.code, None, "", &shape.says, Some(format!("not JSON: {error}")))];
            }
            (Err(error), None) => {
                return vec![self.problem(report::JSON, None, "", "The file is not JSON.", Some(error.clone()))];
            }
            (Ok(root), Some(shape)) => {
                let mismatches = shape.shape.mismatches(root);
                if !mismatches.is_empty() {
                    let mut problems = Vec::new();
                    for mismatch in mismatches {
                        if !problems
                            .iter()
                            .any(|problem: &Problem| problem.location == mismatch.location)
                        {
                            problems.push(self.problem(
                                &shape.code,
                                None,
                                &mismatch.location,
                                &shape.says,
                                Some(mismatch.detail),
                            ));
                        }
                    }
                    return problems;
                }
                root
            }
            (Ok(root), None) => root,
        };

        let mut context = expr::root_context(to_cel(root));
        for (name, value) in &self.values {
            match value.eval(&context) {
                Ok(value) => context.add_variable_from_value(name.clone(), value),
                Err(error) => return vec![self.expression_problem("", format!("the value {name}: {error}"))],
            }
        }
        for graph in &self.graphs {
            match graph.evaluate(&context, root) {
                Ok(value) => context.add_variable_from_value(graph.name.clone(), value),
                Err(error) => return vec![self.expression_problem("", format!("the graph {}: {error}", graph.name))],
            }
        }

        let mut problems: Vec<Problem> = Vec::new();
        let mut converted: HashMap<String, CelValue> = HashMap::new();
        for phase in 0..self.phases.len() {
            for rule in self.rules.iter().filter(|rule| rule.phase_index == phase) {
                for node in rule.pattern.select(root) {
                    let this = converted
                        .entry(node.pointer.clone())
                        .or_insert_with(|| to_cel(node.value))
                        .clone();
                    let mut scope = context.new_inner_scope();
                    scope.add_variable_from_value("self", this);
                    scope.add_variable_from_value("index", CelValue::Int(node.index));
                    scope.add_variable_from_value("path", node.path.clone());
                    let found = match rule.check.eval(&scope) {
                        Ok(CelValue::Bool(true)) => None,
                        Ok(CelValue::Bool(false)) => {
                            Some(self.problem(&rule.id, Some(rule.strength), &node.pointer, &rule.says, None))
                        }
                        Ok(other) => Some(self.expression_problem(
                            &node.pointer,
                            format!("the rule {} gave {other:?}, not true or false", rule.id),
                        )),
                        Err(error) => {
                            Some(self.expression_problem(&node.pointer, format!("the rule {}: {error}", rule.id)))
                        }
                    };
                    if let Some(problem) = found {
                        if !problems
                            .iter()
                            .any(|seen| seen.code == problem.code && seen.location == problem.location)
                        {
                            problems.push(problem);
                        }
                    }
                }
            }
            if !problems.is_empty() {
                break;
            }
        }
        problems
    }

    /// Runs the pack's own examples: every case of `examples/cases.json` in the pack's folder `dir`. A file under
    /// `examples/pass` must pass; a file under `examples/fail` must have exactly the problem codes its case lists.
    /// Every file under those two folders must have a case.
    ///
    /// # Errors
    ///
    /// When the cases cannot be read, or a file is missing, in the wrong folder or without a case.
    pub fn test(&self, dir: impl AsRef<Path>) -> Result<Vec<Outcome>, PackError> {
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
        cases.run(&examples, |_| Ok(std::slice::from_ref(self)))
    }
}

fn shape_check(id: &str, entry: &ShapeEntry, bytes: &[u8]) -> Result<ShapeCheck, PackError> {
    if !safe_path(&entry.schema) {
        return Err(PackError::new(
            "pack.json",
            format!("the schema {:?} is outside the pack", entry.schema),
        ));
    }
    let schema = parse(&entry.schema, bytes)?;
    let shape = Shape::new(&schema).map_err(|error| PackError::new(&entry.schema, error))?;
    Ok(ShapeCheck {
        shape,
        code: entry.code.clone().unwrap_or_else(|| format!("{id}.shape")),
        says: entry
            .says
            .clone()
            .unwrap_or_else(|| format!("The file does not have the shape the {id} pack requires.")),
    })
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
            pattern: pattern("rules.json", &what, &entry.target)?,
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

    /// Checks the file of each case, relative to `dir`, with the packs `packs_for` gives for it.
    ///
    /// # Errors
    ///
    /// When a file cannot be read or `packs_for` fails.
    pub fn run<'a>(
        &self,
        dir: &Path,
        mut packs_for: impl FnMut(&Case) -> Result<&'a [Pack], PackError>,
    ) -> Result<Vec<Outcome>, PackError> {
        let mut outcomes = Vec::with_capacity(self.cases.len());
        for case in &self.cases {
            let path: PathBuf = dir.join(&case.file);
            let text = fs::read_to_string(&path)
                .map_err(|error| PackError::new(path.display().to_string(), error.to_string()))?;
            let report = crate::check(&text, packs_for(case)?);
            outcomes.push(Outcome {
                file: case.file.clone(),
                expected: case.problems.iter().cloned().collect(),
                found: report.codes(),
            });
        }
        Ok(outcomes)
    }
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
        let unknown = json!({"id": "p", "version": "0.1.0", "says": "x", "kinds": {}});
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
        let twice = json!({"id": "p", "version": "0.1.0", "says": "x", "values": [{"name": "a", "is": "1"}],
            "graphs": [{"name": "a", "nodes": "/n/*", "edges": "[]"}]});
        assert_eq!(error(&twice, &json!([])), "pack.json: the name \"a\" is taken");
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
