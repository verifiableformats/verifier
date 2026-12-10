//! Checking a file: finding the packs it needs, its shape, the nodes of each kind, and then every rule.
//!
//! A check runs in gates. The packs come first: the packs given, the packs the file uses and the packs those depend
//! on, each found in the library. Then the shape of the file for every pack. Then the nodes of each kind, found by
//! the packs' locators, each against its kind's schema. Rules run only when all of that found nothing, each pack's
//! phases in order, a phase only when the pack's earlier phases found nothing.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::Arc;

use cel::Value as CelValue;
use serde_json::Value;

use crate::expr::{self, to_cel};
use crate::library::Library;
use crate::pack::{CRITERIA, Pack};
use crate::report::{self, Problem, Report, WaiversRef};
use crate::rule::{Node, Selector, split_kind};
use crate::waiver::{Waivers, waivable};

/// The sentence of a problem with the packs of a check.
const PACK_SAYS: &str = "A pack the check needs is missing or does not fit with the other packs.";

/// The sentence of a problem with the kind the file gives a node.
const KIND_SAYS: &str = "The file gives a part a kind that no pack in use declares.";

fn problem(pack: &str, code: &str, location: &str, says: &str, detail: Option<String>) -> Problem {
    Problem {
        code: code.to_owned(),
        pack: pack.to_owned(),
        strength: None,
        location: location.to_owned(),
        says: says.to_owned(),
        detail,
        waived: None,
    }
}

fn expression_problem(pack: &str, location: &str, detail: String) -> Problem {
    problem(
        pack,
        report::EXPRESSION,
        location,
        "A rule of the pack could not be evaluated.",
        Some(detail),
    )
}

fn pack_problem(pack: &str, location: &str, detail: String) -> Problem {
    problem(pack, report::PACK, location, PACK_SAYS, Some(detail))
}

/// Adds a problem unless one with the same code and location is already there.
fn push(problems: &mut Vec<Problem>, found: Problem) {
    if !problems
        .iter()
        .any(|seen| seen.code == found.code && seen.location == found.location)
    {
        problems.push(found);
    }
}

/// What a check reads besides the file: the packs given, the library the rest are found in, the criteria of the
/// wish and the person's waivers.
pub(crate) struct Inputs<'a> {
    pub given: &'a [Pack],
    pub library: &'a Library,
    pub criteria: Option<&'a Pack>,
    pub waivers: Option<&'a Waivers>,
}

/// Checks a file with the packs given, finding the packs it uses and the packs they depend on in the library, then
/// runs the criteria and applies the waivers.
pub(crate) fn run(text: &str, inputs: &Inputs<'_>) -> Report {
    let (mut report, set) = problems_of(text, inputs);
    report.criteria = inputs.criteria.map(|criteria| criteria.sha256().to_owned());
    if let Some(waivers) = inputs.waivers {
        let packs: Vec<&Pack> = set.into_iter().chain(inputs.criteria).collect();
        report.waivers = Some(judge(waivers, &packs, &mut report));
        report.passed = report.problems.iter().all(|problem| problem.waived.is_some());
    }
    report
}

/// Refuses the waivers that name no rule of the check, or a rule that cannot be waived, and lists the waivers that
/// matched no problem.
fn judge(waivers: &Waivers, packs: &[&Pack], report: &mut Report) -> WaiversRef {
    let mut unused = Vec::new();
    for waiver in waivers.waivers() {
        let rule = packs.iter().find_map(|pack| {
            pack.rules()
                .iter()
                .find(|rule| rule.id == waiver.rule)
                .map(|rule| (*pack, rule))
        });
        let refused = match rule {
            None => Some(format!(
                "{} is not a rule of the packs or criteria of the check",
                waiver.rule
            )),
            Some((_, rule)) if !waivable(rule.strength) => Some(format!(
                "{} is a {} rule, which nobody waives",
                waiver.rule, rule.strength
            )),
            Some(_) => None,
        };
        if let Some(detail) = refused {
            let pack = rule.map_or("waivers", |(pack, _)| pack.id());
            push(
                &mut report.problems,
                problem(pack, report::WAIVER, &waiver.at, "A waiver is refused.", Some(detail)),
            );
        } else if !report
            .problems
            .iter()
            .any(|problem| problem.waived.as_ref() == Some(waiver))
        {
            unused.push(waiver.clone());
        }
    }
    WaiversRef {
        sha256: waivers.sha256().to_owned(),
        unused,
    }
}

fn problems_of<'a>(text: &str, inputs: &Inputs<'a>) -> (Report, Vec<&'a Pack>) {
    let parsed: Result<Value, String> = serde_json::from_str(text).map_err(|error| error.to_string());
    let mut problems = Vec::new();
    let set = resolve(inputs.given, inputs.library, parsed.as_ref().ok(), &mut problems);
    if let Some(criteria) = inputs.criteria {
        fit_criteria(&set, criteria, &mut problems);
    }
    let references = set.iter().map(|pack| pack.reference()).collect();
    let root = match &parsed {
        Ok(root) => root,
        Err(error) => {
            for pack in &set {
                match &pack.shape {
                    Some(shape) => push(
                        &mut problems,
                        problem(
                            pack.id(),
                            &shape.code,
                            "",
                            &shape.says,
                            Some(format!("not JSON: {error}")),
                        ),
                    ),
                    None => problems.push(problem(
                        pack.id(),
                        report::JSON,
                        "",
                        "The file is not JSON.",
                        Some(error.clone()),
                    )),
                }
            }
            return (Report::new(text, references, problems), set);
        }
    };
    if problems.is_empty() {
        find(&set, inputs.criteria, inputs.waivers, root, &mut problems);
    }
    (Report::new(text, references, problems), set)
}

/// The criteria must fit the packs of the check: no pack takes their id, no code of theirs is a code of a pack, and
/// every kind they target is declared by a pack of the check.
fn fit_criteria(set: &[&Pack], criteria: &Pack, problems: &mut Vec<Problem>) {
    if set.iter().any(|pack| pack.id() == CRITERIA) {
        push(
            problems,
            pack_problem(CRITERIA, "", format!("a pack of the check has the id {CRITERIA}")),
        );
    }
    for rule in criteria.rules() {
        let owner = set.iter().find(|pack| {
            pack.rules().iter().any(|theirs| theirs.id == rule.id)
                || pack.shape.as_ref().is_some_and(|shape| shape.code == rule.id)
        });
        if let Some(owner) = owner {
            push(
                problems,
                pack_problem(
                    CRITERIA,
                    "",
                    format!("the code {} is also a code of {}", rule.id, owner.id()),
                ),
            );
        }
        if let Selector::Kind(kind) = &rule.selector {
            let declared = split_kind(kind)
                .is_some_and(|(id, name)| set.iter().any(|pack| pack.id() == id && pack.kinds.contains_key(name)));
            if !declared {
                push(
                    problems,
                    pack_problem(
                        CRITERIA,
                        "",
                        format!("the criterion {} targets {kind}, which no pack declares", rule.id),
                    ),
                );
            }
        }
    }
}

/// What every expression of a check reads besides its own names: the file as `root`, and every kind of the packs in
/// use, sorted, as `kinds`.
struct Base {
    root: CelValue,
    kinds: CelValue,
}

impl Base {
    fn new(set: &[&Pack], root: &Value) -> Self {
        let kinds: BTreeSet<String> = set
            .iter()
            .flat_map(|pack| pack.kinds().map(move |name| format!("{}:{name}", pack.id())))
            .collect();
        Self {
            root: to_cel(root),
            kinds: CelValue::List(Arc::new(
                kinds.into_iter().map(|kind| CelValue::String(Arc::new(kind))).collect(),
            )),
        }
    }

    fn context(&self) -> cel::Context<'static, 'static> {
        let mut context = expr::root_context(self.root.clone());
        context.add_variable_from_value("kinds", self.kinds.clone());
        context
    }
}

/// The shape, the kinds and the rules, gate after gate.
fn find(set: &[&Pack], criteria: Option<&Pack>, waivers: Option<&Waivers>, root: &Value, problems: &mut Vec<Problem>) {
    for pack in set {
        let Some(shape) = &pack.shape else { continue };
        let Some(file) = &shape.file else { continue };
        for mismatch in file.mismatches(root) {
            push(
                problems,
                problem(
                    pack.id(),
                    &shape.code,
                    &mismatch.location,
                    &shape.says,
                    Some(mismatch.detail),
                ),
            );
        }
    }
    if !problems.is_empty() {
        return;
    }
    let base = Base::new(set, root);
    let located = locate(set, root, &base, problems);
    if !problems.is_empty() {
        return;
    }
    for (kind, node) in &located {
        let (id, name) = split_kind(kind).expect("a located kind names a pack and a kind");
        let pack = set
            .iter()
            .find(|pack| pack.id() == id)
            .expect("a located kind's pack is in use");
        let shape = pack.shape.as_ref().expect("a pack with kinds checks shape");
        for mismatch in pack.kinds[name].mismatches(node.value) {
            push(
                problems,
                problem(
                    id,
                    &shape.code,
                    &format!("{}{}", node.pointer, mismatch.location),
                    &shape.says,
                    Some(mismatch.detail),
                ),
            );
        }
    }
    if !problems.is_empty() {
        return;
    }
    let (visible, own) = names(set, root, &base, problems);
    for pack in set {
        if let Some(names) = visible.get(pack.id()) {
            rules(pack, names, root, &base, &located, waivers, problems);
        }
    }
    if let Some(criteria) = criteria {
        if own.len() == set.len() {
            rules(criteria, &shared(&own), root, &base, &located, waivers, problems);
        }
    }
}

/// The names criteria read: every value and graph of every pack of the check, except a name two packs share.
fn shared(own: &HashMap<String, Vec<(String, CelValue)>>) -> Vec<(String, CelValue)> {
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    for names in own.values() {
        for (name, _) in names {
            *count.entry(name).or_default() += 1;
        }
    }
    let mut names: Vec<(String, CelValue)> = own
        .values()
        .flatten()
        .filter(|(name, _)| count[name.as_str()] == 1)
        .cloned()
        .collect();
    names.sort_by(|a, b| a.0.cmp(&b.0));
    names
}

/// The packs of a check: the packs given, then, pack after pack, the packs each uses in the file and the packs it
/// depends on. Anything missing, or two versions of one pack, is a problem.
fn resolve<'a>(
    given: &'a [Pack],
    library: &'a Library,
    root: Option<&Value>,
    problems: &mut Vec<Problem>,
) -> Vec<&'a Pack> {
    let mut set: Vec<&Pack> = Vec::new();
    let add =
        |set: &mut Vec<&'a Pack>, pack: &'a Pack, asker: &str, location: &str, problems: &mut Vec<Problem>| match set
            .iter()
            .find(|held| held.id() == pack.id())
        {
            Some(held) if held.version() != pack.version() => push(
                problems,
                pack_problem(
                    asker,
                    location,
                    format!(
                        "two versions of {}: {} and {}",
                        pack.id(),
                        held.version(),
                        pack.version()
                    ),
                ),
            ),
            Some(_) => {}
            None => set.push(pack),
        };
    for pack in given {
        add(&mut set, pack, pack.id(), "", problems);
    }
    let mut at = 0;
    while at < set.len() {
        let pack = set[at];
        at += 1;
        let asked = uses(pack, root, problems);
        let depends = pack
            .depends
            .iter()
            .map(|(id, version)| (id.clone(), version.clone(), String::new()));
        for (id, version, location) in asked.into_iter().chain(depends) {
            match set
                .iter()
                .find(|held| held.id() == id)
                .copied()
                .or_else(|| library.get(&id, &version))
            {
                Some(found) if found.version() == version => add(&mut set, found, pack.id(), &location, problems),
                Some(found) => push(
                    problems,
                    pack_problem(
                        pack.id(),
                        &location,
                        format!("two versions of {id}: {} and {version}", found.version()),
                    ),
                ),
                None => {
                    let held = library.versions(&id);
                    let detail = if held.is_empty() {
                        format!("{id}@{version} is not in the library")
                    } else {
                        format!("{id}@{version} is not in the library, which holds {}", held.join(", "))
                    };
                    push(problems, pack_problem(pack.id(), &location, detail));
                }
            }
        }
    }
    fit(&set, problems);
    set
}

/// The packs a format pack's `uses` field names in a file, as id and version.
pub(crate) fn uses_of(text: &str, pack: &Pack) -> Result<Vec<(String, String)>, String> {
    let root: Value = serde_json::from_str(text).map_err(|error| format!("not JSON: {error}"))?;
    let mut problems = Vec::new();
    let asked = uses(pack, Some(&root), &mut problems);
    match problems.into_iter().next() {
        Some(problem) => Err(format!(
            "at {:?}: {}",
            problem.location,
            problem.detail.unwrap_or(problem.says)
        )),
        None => Ok(asked.into_iter().map(|(id, version, _)| (id, version)).collect()),
    }
}

/// The packs a pack's `uses` field names in the file, as id, version and location.
fn uses(pack: &Pack, root: Option<&Value>, problems: &mut Vec<Problem>) -> Vec<(String, String, String)> {
    let (Some(at), Some(root)) = (&pack.uses, root) else {
        return Vec::new();
    };
    let Some(node) = at.select(root).into_iter().next() else {
        return Vec::new();
    };
    let Value::Array(items) = node.value else {
        push(
            problems,
            pack_problem(
                pack.id(),
                &node.pointer,
                "the packs a file uses are a list of id@version".into(),
            ),
        );
        return Vec::new();
    };
    let mut asked = Vec::new();
    for (position, item) in items.iter().enumerate() {
        let location = format!("{}/{position}", node.pointer);
        match item.as_str().and_then(|text| text.split_once('@')) {
            Some((id, version)) if !id.is_empty() && !version.is_empty() => {
                asked.push((id.to_owned(), version.to_owned(), location));
            }
            _ => push(
                problems,
                pack_problem(pack.id(), &location, format!("{item} is not id@version")),
            ),
        }
    }
    asked
}

/// The packs of one check must fit together: every kind a pack names from another pack exists, no two packs share
/// a problem code, a pack's names do not clash with the names of the packs it depends on, no pack depends on a pack
/// of a higher layer, and no pack depends on itself through others.
fn fit(set: &[&Pack], problems: &mut Vec<Problem>) {
    let by_id: BTreeMap<&str, &Pack> = set.iter().map(|pack| (pack.id(), *pack)).collect();
    let mut codes: BTreeMap<&str, &str> = BTreeMap::new();
    for pack in set {
        for kind in pack.foreign_kinds() {
            let (id, name) = split_kind(kind).expect("a pack names kinds as pack:Kind");
            if by_id.get(id).is_some_and(|other| !other.kinds.contains_key(name)) {
                push(
                    problems,
                    pack_problem(pack.id(), "", format!("{id} declares no kind {name}")),
                );
            }
        }
        let shape = pack.shape.as_ref().map(|shape| shape.code.as_str());
        for code in shape
            .into_iter()
            .chain(pack.rules().iter().map(|rule| rule.id.as_str()))
        {
            match codes.get(code) {
                Some(owner) if *owner != pack.id() => push(
                    problems,
                    pack_problem(pack.id(), "", format!("the code {code} is also a code of {owner}")),
                ),
                Some(_) => {}
                None => {
                    codes.insert(code, pack.id());
                }
            }
        }
        for dependency in pack.depends.keys().filter_map(|id| by_id.get(id.as_str())) {
            if let (Some(own), Some(theirs)) = (pack.layer(), dependency.layer()) {
                if theirs <= own {
                    continue;
                }
                push(
                    problems,
                    pack_problem(
                        pack.id(),
                        "",
                        format!(
                            "the {own} pack {} depends on {}, of the higher layer {theirs}",
                            pack.id(),
                            dependency.id()
                        ),
                    ),
                );
            }
        }
        let mut seen: BTreeMap<&str, &str> = pack.names().map(|name| (name, pack.id())).collect();
        for dependency in pack.depends.keys().filter_map(|id| by_id.get(id.as_str())) {
            for name in dependency.names() {
                if let Some(owner) = seen.insert(name, dependency.id()) {
                    push(
                        problems,
                        pack_problem(
                            pack.id(),
                            "",
                            format!("the name {name} is in both {owner} and {}", dependency.id()),
                        ),
                    );
                }
            }
        }
    }
    if let Err(looped) = order(set) {
        push(
            problems,
            pack_problem(looped.id(), "", "the packs depend on each other in a loop".into()),
        );
    }
}

/// The packs in an order in which each comes after the packs it depends on, or a pack on a loop.
fn order<'a>(set: &[&'a Pack]) -> Result<Vec<&'a Pack>, &'a Pack> {
    let mut done: Vec<&Pack> = Vec::with_capacity(set.len());
    let mut left: VecDeque<&Pack> = set.iter().copied().collect();
    let mut stalled = 0;
    while let Some(pack) = left.pop_front() {
        let ready = pack
            .depends
            .keys()
            .all(|id| done.iter().any(|held| held.id() == id) || !set.iter().any(|held| held.id() == id));
        if ready {
            done.push(pack);
            stalled = 0;
        } else {
            left.push_back(pack);
            stalled += 1;
            if stalled > left.len() {
                return Err(left[0]);
            }
        }
    }
    Ok(done)
}

/// Every node of a kind: first what each pack's top-level locators find in the file, then, again and again, what
/// locators find inside nodes of the kinds they look in. Each node is located once per kind.
fn locate<'a>(set: &[&Pack], root: &'a Value, base: &Base, problems: &mut Vec<Problem>) -> Vec<(String, Node<'a>)> {
    let context = base.context();
    let mut located: Vec<(String, Node<'a>)> = Vec::new();
    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
    let mut next = 0;
    let mut parent: Option<(String, Node<'a>)> = None;
    loop {
        for pack in set {
            for locator in &pack.locators {
                if locator.within.as_ref() != parent.as_ref().map(|(kind, _)| kind) {
                    continue;
                }
                let base = parent.as_ref().map_or(root, |(_, node)| node.value);
                for child in locator.at.select(base) {
                    let node = match &parent {
                        None => child,
                        Some((_, outer)) => join(outer, child),
                    };
                    let mut scope = context.new_inner_scope();
                    scope.add_variable_from_value("self", to_cel(node.value));
                    scope.add_variable_from_value("index", CelValue::Int(node.index));
                    scope.add_variable_from_value("path", node.path.clone());
                    let kind = match locator.kind.eval(&scope) {
                        Ok(CelValue::Null) => continue,
                        Ok(CelValue::String(kind)) if kind.is_empty() => continue,
                        Ok(CelValue::String(kind)) => kind.to_string(),
                        Ok(other) => {
                            push(
                                problems,
                                expression_problem(
                                    pack.id(),
                                    &node.pointer,
                                    format!("a locator gave {other:?}, not a kind, null or empty text"),
                                ),
                            );
                            continue;
                        }
                        Err(error) => {
                            push(
                                problems,
                                expression_problem(pack.id(), &node.pointer, format!("a locator: {error}")),
                            );
                            continue;
                        }
                    };
                    let declared = split_kind(&kind).and_then(|(id, name)| {
                        set.iter()
                            .find(|held| held.id() == id)
                            .filter(|held| held.kinds.contains_key(name))
                    });
                    if declared.is_none() {
                        push(
                            problems,
                            problem(
                                pack.id(),
                                report::KIND,
                                &node.pointer,
                                KIND_SAYS,
                                Some(format!("the kind {kind:?}")),
                            ),
                        );
                        continue;
                    }
                    if seen.insert((node.pointer.clone(), kind.clone())) {
                        located.push((kind, node));
                    }
                }
            }
        }
        let Some(item) = located.get(next) else { break };
        parent = Some(item.clone());
        next += 1;
    }
    located
}

/// A node found inside another, with its pointer, path and index taken from the file.
fn join<'a>(outer: &Node<'a>, inner: Node<'a>) -> Node<'a> {
    let mut path = outer.path.clone();
    path.extend(inner.path);
    Node {
        pointer: format!("{}{}", outer.pointer, inner.pointer),
        path,
        index: if inner.index < 0 { outer.index } else { inner.index },
        value: inner.value,
    }
}

/// The names each pack's rules read: the values and graphs of the packs it depends on, then its own, computed after
/// those packs. A pack whose names cannot be computed, or that depends on such a pack, has no entry, and its rules do
/// not run.
fn names(set: &[&Pack], root: &Value, base: &Base, problems: &mut Vec<Problem>) -> (Scopes, Scopes) {
    let mut own: Scopes = HashMap::new();
    let mut visible = HashMap::new();
    'packs: for pack in order(set).unwrap_or_default() {
        let mut names = Vec::new();
        for id in pack.depends.keys() {
            match own.get(id) {
                Some(theirs) => names.extend(theirs.iter().cloned()),
                None => continue 'packs,
            }
        }
        let mut context = base.context();
        for (name, value) in &names {
            context.add_variable_from_value(name.clone(), value.clone());
        }
        let mut mine = Vec::new();
        for (name, value) in &pack.values {
            match value.eval(&context) {
                Ok(value) => {
                    context.add_variable_from_value(name.clone(), value.clone());
                    mine.push((name.clone(), value));
                }
                Err(error) => {
                    push(
                        problems,
                        expression_problem(pack.id(), "", format!("the value {name}: {error}")),
                    );
                    continue 'packs;
                }
            }
        }
        for graph in &pack.graphs {
            match graph.evaluate(&context, root) {
                Ok(value) => {
                    context.add_variable_from_value(graph.name.clone(), value.clone());
                    mine.push((graph.name.clone(), value));
                }
                Err(error) => {
                    push(
                        problems,
                        expression_problem(pack.id(), "", format!("the graph {}: {error}", graph.name)),
                    );
                    continue 'packs;
                }
            }
        }
        names.extend(mine.iter().cloned());
        own.insert(pack.id().to_owned(), mine);
        visible.insert(pack.id().to_owned(), names);
    }
    (visible, own)
}

/// Names and their values, by pack id.
type Scopes = HashMap<String, Vec<(String, CelValue)>>;

/// Runs a pack's rules, phase after phase, a phase only when the pack's earlier phases found nothing.
fn rules(
    pack: &Pack,
    names: &[(String, CelValue)],
    root: &Value,
    base: &Base,
    located: &[(String, Node<'_>)],
    waivers: Option<&Waivers>,
    problems: &mut Vec<Problem>,
) {
    let mut context = base.context();
    for (name, value) in names {
        context.add_variable_from_value(name.clone(), value.clone());
    }
    let mut found: Vec<Problem> = Vec::new();
    let mut converted: HashMap<String, CelValue> = HashMap::new();
    for phase in 0..pack.phases.len() {
        for rule in pack.rules().iter().filter(|rule| rule.phase_index == phase) {
            let nodes: Vec<Node<'_>> = match &rule.selector {
                Selector::Pattern(pattern) => pattern.select(root),
                Selector::Kind(kind) => located
                    .iter()
                    .filter(|(held, _)| held == kind)
                    .map(|(_, node)| node.clone())
                    .collect(),
            };
            for node in nodes {
                let this = converted
                    .entry(node.pointer.clone())
                    .or_insert_with(|| to_cel(node.value))
                    .clone();
                let mut scope = context.new_inner_scope();
                scope.add_variable_from_value("self", this);
                scope.add_variable_from_value("index", CelValue::Int(node.index));
                scope.add_variable_from_value("path", node.path.clone());
                let problem = match rule.check.eval(&scope) {
                    Ok(CelValue::Bool(true)) => continue,
                    Ok(CelValue::Bool(false)) => Problem {
                        code: rule.id.clone(),
                        pack: pack.id().to_owned(),
                        strength: Some(rule.strength),
                        location: node.pointer.clone(),
                        says: rule.says.clone(),
                        detail: None,
                        waived: waivers
                            .filter(|_| waivable(rule.strength))
                            .and_then(|waivers| waivers.find(&rule.id, &node.pointer))
                            .cloned(),
                    },
                    Ok(other) => expression_problem(
                        pack.id(),
                        &node.pointer,
                        format!("the rule {} gave {other:?}, not true or false", rule.id),
                    ),
                    Err(error) => {
                        expression_problem(pack.id(), &node.pointer, format!("the rule {}: {error}", rule.id))
                    }
                };
                push(&mut found, problem);
            }
        }
        if found.iter().any(|problem| problem.waived.is_none()) {
            break;
        }
    }
    for problem in found {
        push(problems, problem);
    }
}
