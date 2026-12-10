//! The verify command, run as a person or a VPF runner would run it.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn verify(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_verify"))
        .args(args)
        .current_dir(repository())
        .output()
        .unwrap()
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

const PASSING: &str = "packs/vpf/examples/pass/valid-base.vpf.json";
const FAILING: &str = "packs/vpf/examples/fail/several-problems.vpf.json";

#[test]
fn check_ends_with_0_when_every_file_passes() {
    let output = verify(&["check", PASSING, "--pack", "packs/vpf"]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout(&output), format!("{PASSING}: passes (vpf@1.1.0)\n"));
}

#[test]
fn check_ends_with_1_and_names_each_problem() {
    let output = verify(&["check", PASSING, FAILING, "--pack", "packs/vpf"]);
    assert_eq!(output.status.code(), Some(1));
    let text = stdout(&output);
    assert!(text.contains(&format!("{FAILING}: 5 problems (vpf@1.1.0)")), "{text}");
    assert!(
        text.contains("  step.id at /steps/0: An id is not 1 to 24 small letters"),
        "{text}"
    );
}

#[test]
fn check_writes_json_and_sarif() {
    let output = verify(&["check", FAILING, "--pack", "packs/vpf", "--format", "json"]);
    let reports: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(reports[FAILING]["passed"], false);
    assert_eq!(reports[FAILING]["problems"].as_array().unwrap().len(), 5);

    let path = std::env::temp_dir().join(format!("verify-cli-{}.sarif", std::process::id()));
    let output = verify(&[
        "check",
        FAILING,
        "--pack",
        "packs/vpf",
        "--sarif",
        path.to_str().unwrap(),
    ]);
    assert_eq!(output.status.code(), Some(1));
    let log: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(log["version"], "2.1.0");
    assert_eq!(log["runs"][0]["results"].as_array().unwrap().len(), 5);
}

#[test]
fn test_pack_runs_every_example() {
    let output = verify(&["test-pack", "packs/vpf"]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout(&output),
        "vpf@1.1.0: 218 of 218 examples give what their case says\n"
    );
}

#[test]
fn test_runs_a_suite_of_many_packs() {
    let output = verify(&["test", "conformance/cases.json", "--packs", "conformance/packs"]);
    assert_eq!(output.status.code(), Some(0), "{}", stdout(&output));
}

#[test]
fn check_finds_the_packs_a_file_uses_in_the_library() {
    let good = "conformance/files/forms/good.json";
    let alone = verify(&["check", good, "--pack", "conformance/packs/forms"]);
    assert_eq!(alone.status.code(), Some(1));
    assert!(
        stdout(&alone).contains("verifier.pack at /uses/0"),
        "{}",
        stdout(&alone)
    );

    let output = verify(&[
        "check",
        good,
        "--pack",
        "conformance/packs/forms",
        "--packs",
        "conformance/packs",
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", stdout(&output));
    assert_eq!(
        stdout(&output),
        format!("{good}: passes (forms@0.1.0, dishes@0.2.0, drinks@0.1.0)\n")
    );
}

#[test]
fn test_pack_finds_dependencies_in_the_library() {
    let output = verify(&["test-pack", "packs/vpf", "--packs", "packs"]);
    assert_eq!(output.status.code(), Some(0), "{}", stdout(&output));
}

#[test]
fn check_runs_criteria_and_applies_waivers() {
    let file = "conformance/files/menu/wish-waived.json";
    let output = verify(&[
        "check",
        file,
        "--pack",
        "conformance/packs/menu",
        "--criteria",
        "conformance/files/menu/wish-waived.criteria.json",
        "--waivers",
        "conformance/files/menu/wish-waived.waivers.json",
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", stdout(&output));
    assert!(
        stdout(&output).starts_with(&format!("{file}: passes, 1 waived (menu@0.1.0, criteria)\n")),
        "{}",
        stdout(&output)
    );

    let unwaived = verify(&[
        "check",
        file,
        "--pack",
        "conformance/packs/menu",
        "--criteria",
        "conformance/files/menu/wish-waived.criteria.json",
    ]);
    assert_eq!(unwaived.status.code(), Some(1));
}

#[test]
fn check_as_criteria_or_waivers_reads_the_file_itself() {
    let criteria = verify(&[
        "check",
        "conformance/files/menu/wish-met.criteria.json",
        "--as",
        "criteria",
    ]);
    assert_eq!(criteria.status.code(), Some(0));
    assert_eq!(
        stdout(&criteria),
        "conformance/files/menu/wish-met.criteria.json: valid, 2 criteria\n"
    );
    let not_criteria = verify(&["check", "conformance/packs/menu/rules.json", "--as", "criteria"]);
    assert_eq!(not_criteria.status.code(), Some(1));
    assert!(
        stdout(&not_criteria).contains("not valid: the rule menu.price is craft"),
        "{}",
        stdout(&not_criteria)
    );
    let waivers = verify(&[
        "check",
        "conformance/files/menu/practice-waived.waivers.json",
        "--as",
        "waivers",
    ]);
    assert_eq!(
        stdout(&waivers),
        "conformance/files/menu/practice-waived.waivers.json: valid, 1 waiver\n"
    );
}

#[test]
fn explain_says_what_a_code_means() {
    let output = verify(&["explain", "file.invalid", "--pack", "packs/vpf"]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        stdout(&output),
        "file.invalid (vpf@1.1.0, shape)\n  The file is not a plan in VPF 1.1.\n"
    );
}

#[test]
fn a_pack_that_cannot_be_read_ends_with_2() {
    let output = verify(&["check", PASSING, "--pack", "conformance/files"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .starts_with("verify: conformance/files: ")
    );
}

#[test]
fn check_refuses_a_folder_of_packs_that_differs_from_its_lock() {
    let folder = tempfile::tempdir().unwrap();
    let drinks = folder.path().join("drinks@0.1.0");
    std::fs::create_dir(&drinks).unwrap();
    for file in ["pack.json", "rules.json", "Drink.schema.json"] {
        std::fs::copy(
            repository().join("conformance/packs/drinks").join(file),
            drinks.join(file),
        )
        .unwrap();
    }
    let lock = |sha256: &str| {
        format!(
            r#"{{"packs": [{{"id": "drinks", "version": "0.1.0", "repository": "verifiableformats/drinks",
                "commit": "{commit}", "url": "https://example.org/drinks.tar.gz", "archive": "{archive}",
                "sha256": "{sha256}", "builder": "https://github.com/verifiableformats/drinks/.github/workflows/r.yml"}}]}}"#,
            commit = "a".repeat(40),
            archive = "b".repeat(64),
        )
    };
    let file = "conformance/files/forms/good.json";
    let library = folder.path().to_str().unwrap();
    let run = || verify(&["check", file, "--pack", "conformance/packs/forms", "--packs", library]);

    std::fs::write(folder.path().join("packs.lock"), lock(&"0".repeat(64))).unwrap();
    let changed = run();
    assert_eq!(changed.status.code(), Some(2));
    let said = String::from_utf8(changed.stderr).unwrap();
    assert!(said.contains("drinks@0.1.0 changed since it was fetched"), "{said}");

    let digest = vf_verifier::Pack::load(&drinks).unwrap().sha256().to_owned();
    std::fs::write(folder.path().join("packs.lock"), lock(&digest)).unwrap();
    let locked = run();
    let said = String::from_utf8(locked.stderr).unwrap();
    assert!(!said.contains("packs.lock"), "{said}");
}

#[test]
fn fetch_needs_a_pack_or_a_file() {
    let output = verify(&["fetch", "--into", "unused"]);
    assert_eq!(output.status.code(), Some(2));
    let output = verify(&[
        "fetch",
        "--use",
        "food",
        "--into",
        "unused",
        "--catalog",
        "missing.json",
    ]);
    assert_eq!(output.status.code(), Some(2));
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("food is not id@version")
    );
}
