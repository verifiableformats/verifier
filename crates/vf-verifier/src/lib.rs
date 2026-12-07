//! A deterministic engine that checks files against packs of rules.
//!
//! A pack holds the knowledge of a domain as data: a JSON Schema the file must meet, values and graphs computed from
//! the file, and rules written in the Common Expression Language (CEL), each with a strength, a plain sentence and an
//! origin. The engine knows no domain. It reads packs, checks a file and reports every problem with a stable code and
//! a JSON Pointer to where it is. The same file and the same packs always give the same report: no rule reads a clock,
//! a network or anything random.
//!
//! ```no_run
//! let pack = vf_verifier::Pack::load("packs/vpf")?;
//! let text = std::fs::read_to_string("plan.vpf.json")?;
//! let report = vf_verifier::check(&text, &[pack]);
//! print!("{}", report.to_text("plan.vpf.json"));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod cases;
mod check;
mod expr;
mod functions;
mod graph;
mod library;
mod pack;
mod report;
mod rule;
mod shape;

pub use cases::{Case, Cases, Outcome};
pub use library::Library;
pub use pack::{PACK_SCHEMA, Pack, PackError, RULES_SCHEMA, Source};
pub use report::{EXPRESSION, JSON, KIND, PACK, PackRef, Problem, Report, sarif};
pub use rule::{Rule, Strength};

/// Checks a file, given as text, with the packs given, and reports every problem they find. A pack the file uses, or
/// a pack depends on, is a problem, since there is no library to find it in: use [`check_with`] for those.
pub fn check(text: &str, packs: &[Pack]) -> Report {
    check::run(text, packs, &Library::default())
}

/// Checks a file, given as text, with the packs given and every pack the file uses or they depend on, found in
/// `library`, and reports every problem they find.
pub fn check_with(text: &str, packs: &[Pack], library: &Library) -> Report {
    check::run(text, packs, library)
}
