//! The `verify` command: checks files against verifier packs, runs a pack's own examples and explains problem codes.
//!
//! It ends with 0 when everything passes, 1 when a file has a problem or an example fails, and 2 when it cannot do
//! what was asked, such as reading a pack.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};
use vf_verifier::{Cases, Check, Criteria, Library, Outcome, Pack, PackError, Report, Waivers, sarif};

mod fetch;

#[derive(Parser)]
#[command(
    name = "verify",
    version,
    about = "Check files against verifier packs, deterministically."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Check files with packs; ends with 0 only when every file passes.
    Check {
        /// The files to check.
        #[arg(required = true)]
        files: Vec<PathBuf>,
        /// A pack folder to check with; give it once per pack.
        #[arg(long = "pack", required_unless_present = "as_kind")]
        packs: Vec<PathBuf>,
        /// The folder of packs where the packs a file uses, and the packs they depend on, are found.
        #[arg(long = "packs")]
        library: Option<PathBuf>,
        /// The criteria of the wish, as a rules file of desires, to run beside the packs' rules.
        #[arg(long)]
        criteria: Option<PathBuf>,
        /// The person's waivers of practice and desire rules at places of the file.
        #[arg(long)]
        waivers: Option<PathBuf>,
        /// Check that the files are themselves criteria or waivers files, instead of checking them with packs.
        #[arg(long = "as", value_enum, id = "as_kind", conflicts_with_all = ["packs", "library", "criteria", "waivers"])]
        as_kind: Option<As>,
        /// How to print the result.
        #[arg(long, value_enum, default_value_t = Format::Text)]
        format: Format,
        /// Also write the result as a SARIF 2.1.0 log to this file.
        #[arg(long)]
        sarif: Option<PathBuf>,
    },
    /// Run the examples of each pack folder; ends with 0 only when every example gives what its case says.
    TestPack {
        /// The pack folders.
        #[arg(required = true)]
        dirs: Vec<PathBuf>,
        /// The folder of packs where the packs the examples use, and the packs they depend on, are found.
        #[arg(long = "packs")]
        library: Option<PathBuf>,
    },
    /// Run a cases file: each file must pass, or have exactly the problem codes its case lists.
    Test {
        /// The cases file; each case's file is relative to its folder.
        cases: PathBuf,
        /// A pack folder to check every case with; give it once per pack.
        #[arg(long = "pack")]
        packs: Vec<PathBuf>,
        /// The folder of packs: cases naming a pack are checked with that pack's folder in it, and the packs a file
        /// uses, and the packs they depend on, are found in it.
        #[arg(long = "packs")]
        packs_dir: Option<PathBuf>,
    },
    /// Fetch from the catalog the packs a file uses and the packs they depend on, prove where each came from, and
    /// lock the folder.
    Fetch {
        /// A file whose packs to fetch, read through the `uses` field of its format pack.
        file: Option<PathBuf>,
        /// A pack folder: the format pack that reads the file's `uses`; the packs it depends on are fetched too.
        #[arg(long = "pack", requires = "file")]
        packs: Vec<PathBuf>,
        /// A pack to fetch, as id@version; give it once per pack.
        #[arg(long = "use", value_name = "ID@VERSION", required_unless_present = "file")]
        uses: Vec<String>,
        /// The folder to fetch into; it is locked in its packs.lock.
        #[arg(long)]
        into: PathBuf,
        /// The catalog: a file or an https address.
        #[arg(long, default_value = fetch::CATALOG)]
        catalog: String,
    },
    /// Say what a problem code means, from the packs that define it.
    Explain {
        /// The problem code.
        code: String,
        /// A pack folder to look in; give it once per pack.
        #[arg(long = "pack", required = true)]
        packs: Vec<PathBuf>,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum As {
    /// A criteria file: a rules file whose every rule is a desire.
    Criteria,
    /// A waivers file.
    Waivers,
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    /// Plain words.
    Text,
    /// The report of each file as JSON.
    Json,
    /// One SARIF 2.1.0 log.
    Sarif,
}

/// Why the command could not do what was asked.
struct Failure(String);

impl From<PackError> for Failure {
    fn from(error: PackError) -> Self {
        Self(error.to_string())
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match cli.command {
        Command::Check {
            files,
            as_kind: Some(kind),
            ..
        } => Ok(run_as(&files, kind)),
        Command::Check {
            files,
            packs,
            library,
            criteria,
            waivers,
            format,
            sarif,
            as_kind: None,
        } => run_check(
            &files,
            &Given {
                packs: &packs,
                library: library.as_deref(),
                criteria: criteria.as_deref(),
                waivers: waivers.as_deref(),
            },
            format,
            sarif.as_deref(),
        ),
        Command::TestPack { dirs, library } => run_test_pack(&dirs, library.as_deref()),
        Command::Test {
            cases,
            packs,
            packs_dir,
        } => run_test(&cases, &packs, packs_dir.as_deref()),
        Command::Fetch {
            file,
            packs,
            uses,
            into,
            catalog,
        } => run_fetch(file.as_deref(), &packs, &uses, &into, &catalog),
        Command::Explain { code, packs } => run_explain(&code, &packs),
    };
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(Failure(message)) => {
            eprintln!("verify: {message}");
            ExitCode::from(2)
        }
    }
}

fn run_fetch(
    file: Option<&Path>,
    dirs: &[PathBuf],
    uses: &[String],
    into: &Path,
    catalog: &str,
) -> Result<bool, Failure> {
    let mut asked = Vec::new();
    for name in uses {
        match name.split_once('@') {
            Some((id, version)) if !id.is_empty() && !version.is_empty() => {
                asked.push((id.to_owned(), version.to_owned()));
            }
            _ => return Err(Failure(format!("{name} is not id@version"))),
        }
    }
    if let Some(file) = file {
        let packs = load_packs(dirs)?;
        if packs.is_empty() {
            return Err(Failure(format!(
                "{}: give the format pack that reads it with --pack",
                file.display()
            )));
        }
        let text = fs::read_to_string(file).map_err(|error| Failure(format!("{}: {error}", file.display())))?;
        for pack in &packs {
            asked.extend(pack.depends().iter().map(|(id, version)| (id.clone(), version.clone())));
            let named =
                vf_verifier::uses(&text, pack).map_err(|error| Failure(format!("{}: {error}", file.display())))?;
            asked.extend(named);
        }
    }
    let web = fetch::Https::new();
    let run = fetch::Fetch {
        web: &web,
        provenance: &fetch::Sigstore,
        verifier: env!("CARGO_PKG_VERSION"),
    };
    let catalog = run.catalog(catalog).map_err(Failure)?;
    let lock = run.run(&catalog, &asked, into).map_err(Failure)?;
    for locked in lock.packs() {
        println!(
            "{}@{}: from {} at {}",
            locked.id,
            locked.version,
            locked.repository,
            &locked.commit[..12]
        );
    }
    println!("{}: {} packs, locked", into.display(), lock.packs().len());
    Ok(true)
}

fn load_packs(dirs: &[PathBuf]) -> Result<Vec<Pack>, Failure> {
    dirs.iter()
        .map(|dir| Pack::load(dir).map_err(|error| Failure(format!("{}: {error}", dir.display()))))
        .collect()
}

fn load_library(dir: Option<&Path>) -> Result<Library, Failure> {
    dir.map_or_else(|| Ok(Library::default()), |dir| Ok(Library::load(dir)?))
}

/// What `verify check` checks files with.
struct Given<'a> {
    packs: &'a [PathBuf],
    library: Option<&'a Path>,
    criteria: Option<&'a Path>,
    waivers: Option<&'a Path>,
}

fn run_as(files: &[PathBuf], kind: As) -> bool {
    let mut passed = true;
    for file in files {
        let name = file.display();
        let read = match kind {
            As::Criteria => Criteria::load(file).map(|criteria| {
                let count = criteria.rules().len();
                format!("{count} criteri{}", if count == 1 { "on" } else { "a" })
            }),
            As::Waivers => Waivers::load(file).map(|waivers| {
                let count = waivers.waivers().len();
                format!("{count} waiver{}", if count == 1 { "" } else { "s" })
            }),
        };
        match read {
            Ok(what) => println!("{name}: valid, {what}"),
            Err(error) => {
                println!("{name}: not valid: {}", error.message);
                passed = false;
            }
        }
    }
    passed
}

fn run_check(files: &[PathBuf], given: &Given<'_>, format: Format, sarif_path: Option<&Path>) -> Result<bool, Failure> {
    let packs = load_packs(given.packs)?;
    let library = load_library(given.library)?;
    let criteria = given.criteria.map(Criteria::load).transpose()?;
    let waivers = given.waivers.map(Waivers::load).transpose()?;
    let mut check = Check::new(&packs).library(&library);
    if let Some(criteria) = &criteria {
        check = check.criteria(criteria);
    }
    if let Some(waivers) = &waivers {
        check = check.waivers(waivers);
    }
    let mut reports: Vec<(String, Report)> = Vec::with_capacity(files.len());
    for file in files {
        let text = fs::read_to_string(file).map_err(|error| Failure(format!("{}: {error}", file.display())))?;
        reports.push((file.display().to_string(), check.run(&text)));
    }
    let named: Vec<(&str, &Report)> = reports.iter().map(|(name, report)| (name.as_str(), report)).collect();
    let log = || serde_json::to_string_pretty(&sarif(&named)).expect("a SARIF log serializes");
    match format {
        Format::Text => reports
            .iter()
            .for_each(|(name, report)| print!("{}", report.to_text(name))),
        Format::Json => {
            let all: BTreeMap<&str, &Report> = named.iter().copied().collect();
            println!("{}", serde_json::to_string_pretty(&all).expect("reports serialize"));
        }
        Format::Sarif => println!("{}", log()),
    }
    if let Some(path) = sarif_path {
        fs::write(path, log() + "\n").map_err(|error| Failure(format!("{}: {error}", path.display())))?;
    }
    Ok(reports.iter().all(|(_, report)| report.passed))
}

fn print_outcomes(name: &str, outcomes: &[Outcome]) -> bool {
    let failed: Vec<&Outcome> = outcomes.iter().filter(|outcome| !outcome.passed()).collect();
    println!(
        "{name}: {} of {} examples give what their case says",
        outcomes.len() - failed.len(),
        outcomes.len()
    );
    for outcome in &failed {
        println!(
            "  {}: expected {:?}, found {:?}",
            outcome.file, outcome.expected, outcome.found
        );
    }
    failed.is_empty()
}

fn run_test_pack(dirs: &[PathBuf], library: Option<&Path>) -> Result<bool, Failure> {
    let library = load_library(library)?;
    let mut passed = true;
    for dir in dirs {
        let pack = Pack::load(dir).map_err(|error| Failure(format!("{}: {error}", dir.display())))?;
        let outcomes = pack.test(dir, &library)?;
        passed &= print_outcomes(&format!("{}@{}", pack.id(), pack.version()), &outcomes);
    }
    Ok(passed)
}

fn run_test(cases_path: &Path, dirs: &[PathBuf], packs_dir: Option<&Path>) -> Result<bool, Failure> {
    let cases = Cases::load(cases_path)?;
    let common = load_packs(dirs)?;
    let mut named: BTreeMap<String, Vec<Pack>> = BTreeMap::new();
    for case in &cases.cases {
        if let Some(name) = &case.pack {
            if !named.contains_key(name) {
                let dir =
                    packs_dir.ok_or_else(|| Failure(format!("{} names the pack {name}; give --packs", case.file)))?;
                let mut packs = load_packs(dirs)?;
                packs.push(Pack::load(dir.join(name)).map_err(|error| Failure(format!("{name}: {error}")))?);
                named.insert(name.clone(), packs);
            }
        } else if common.is_empty() {
            return Err(Failure(format!("{} names no pack; give --pack", case.file)));
        }
    }
    let library = load_library(packs_dir)?;
    let base = cases_path.parent().unwrap_or(Path::new("."));
    let outcomes = cases.run(base, &library, |case| {
        Ok(case
            .pack
            .as_ref()
            .map_or(common.as_slice(), |name| named[name].as_slice()))
    })?;
    Ok(print_outcomes(&cases_path.display().to_string(), &outcomes))
}

fn run_explain(code: &str, dirs: &[PathBuf]) -> Result<bool, Failure> {
    let packs = load_packs(dirs)?;
    let mut found = false;
    for pack in &packs {
        if let Some((shape_code, says)) = pack.shape_code() {
            if shape_code == code {
                println!("{code} ({}@{}, shape)\n  {says}", pack.id(), pack.version());
                found = true;
            }
        }
        for rule in pack.rules().iter().filter(|rule| rule.id == code) {
            let target = if rule.target.is_empty() {
                "the whole file"
            } else {
                &rule.target
            };
            println!("{code} ({}@{}, {})", pack.id(), pack.version(), rule.strength);
            println!(
                "  {}\n  looks at: {target}\n  holds when: {}\n  origin: {}",
                rule.says,
                rule.check(),
                rule.origin
            );
            found = true;
        }
    }
    if !found {
        return Err(Failure(format!("no pack given defines the code {code}")));
    }
    Ok(true)
}
