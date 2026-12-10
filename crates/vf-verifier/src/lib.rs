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
mod catalog;
mod check;
mod criteria;
mod expr;
mod functions;
mod graph;
mod library;
mod lock;
mod pack;
mod report;
mod rule;
mod shape;
mod waiver;

pub use cases::{Case, Cases, Outcome};
pub use catalog::{CATALOG_SCHEMA, Catalog, Entry};
pub use criteria::Criteria;
pub use library::Library;
pub use lock::{LOCK_FILE, LOCK_SCHEMA, Lock, Locked};
pub use pack::{Layer, PACK_SCHEMA, Pack, PackError, RULES_SCHEMA, Source};
pub use report::{EXPRESSION, JSON, KIND, PACK, PackRef, Problem, Report, WAIVER, WaiversRef, sarif};
pub use rule::{Rule, Strength};
pub use waiver::{WAIVERS_SCHEMA, Waiver, Waivers, waivable};

/// Checks a file, given as text, with the packs given, and reports every problem they find. A pack the file uses, or
/// a pack depends on, is a problem, since there is no library to find it in: use [`check_with`] for those.
pub fn check(text: &str, packs: &[Pack]) -> Report {
    Check::new(packs).run(text)
}

/// Checks a file, given as text, with the packs given and every pack the file uses or they depend on, found in
/// `library`, and reports every problem they find.
pub fn check_with(text: &str, packs: &[Pack], library: &Library) -> Report {
    Check::new(packs).library(library).run(text)
}

/// The packs a file uses, as id and version, read from the field its format pack's `uses` names. A file whose format
/// pack names no such field uses no pack.
///
/// # Errors
///
/// When the text is not JSON, the field is not a list, or an entry of it is not `id@version`.
pub fn uses(text: &str, pack: &Pack) -> Result<Vec<(String, String)>, String> {
    check::uses_of(text, pack)
}

/// A check with everything it may read: the packs given, a library for the packs a file uses and the packs they
/// depend on, the criteria of a wish, and a person's waivers.
///
/// ```no_run
/// use vf_verifier::{Check, Criteria, Library, Pack, Waivers};
///
/// let packs = [Pack::load("packs/core")?];
/// let library = Library::load("packs")?;
/// let criteria = Criteria::load("criteria.json")?;
/// let waivers = Waivers::load("waivers.json")?;
/// let report = Check::new(&packs)
///     .library(&library)
///     .criteria(&criteria)
///     .waivers(&waivers)
///     .run(&std::fs::read_to_string("menu.vbf.json")?);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Check<'a> {
    packs: &'a [Pack],
    library: Option<&'a Library>,
    criteria: Option<&'a Criteria>,
    waivers: Option<&'a Waivers>,
}

impl<'a> Check<'a> {
    /// A check with these packs and nothing else.
    pub fn new(packs: &'a [Pack]) -> Self {
        Self {
            packs,
            library: None,
            criteria: None,
            waivers: None,
        }
    }

    /// Finds the packs a file uses, and the packs they depend on, in this library.
    #[must_use]
    pub fn library(self, library: &'a Library) -> Self {
        Self {
            library: Some(library),
            ..self
        }
    }

    /// Runs the criteria of a wish beside the packs' rules.
    #[must_use]
    pub fn criteria(self, criteria: &'a Criteria) -> Self {
        Self {
            criteria: Some(criteria),
            ..self
        }
    }

    /// Accepts the problems these waivers name, where their rules may be waived.
    #[must_use]
    pub fn waivers(self, waivers: &'a Waivers) -> Self {
        Self {
            waivers: Some(waivers),
            ..self
        }
    }

    /// Checks a file, given as text.
    pub fn run(&self, text: &str) -> Report {
        let empty = Library::default();
        check::run(
            text,
            &check::Inputs {
                given: self.packs,
                library: self.library.unwrap_or(&empty),
                criteria: self.criteria.map(|criteria| &criteria.pack),
                waivers: self.waivers,
            },
        )
    }
}
