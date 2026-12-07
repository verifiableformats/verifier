//! The engine conformance cases: each checks one file with one small pack, finding the packs it uses or depends on
//! among all the conformance packs.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use vf_verifier::{Cases, Library, Pack};

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn every_engine_case_finds_exactly_its_problems() {
    let dir = repository().join("conformance");
    let cases = Cases::load(dir.join("cases.json")).unwrap();
    let library = Library::load(dir.join("packs")).unwrap();
    let mut packs: BTreeMap<String, Vec<Pack>> = BTreeMap::new();
    for case in &cases.cases {
        let name = case.pack.clone().expect("every engine case names its pack");
        packs
            .entry(name)
            .or_insert_with_key(|name| vec![Pack::load(dir.join("packs").join(name)).unwrap()]);
    }
    let outcomes = cases
        .run(&dir, &library, |case| Ok(&packs[case.pack.as_ref().unwrap()]))
        .unwrap();
    let failures: Vec<String> = outcomes
        .iter()
        .filter(|outcome| !outcome.passed())
        .map(|outcome| {
            format!(
                "{}: expected {:?}, found {:?}",
                outcome.file, outcome.expected, outcome.found
            )
        })
        .collect();
    assert!(
        failures.is_empty(),
        "{} of {} cases failed:\n{}",
        failures.len(),
        outcomes.len(),
        failures.join("\n")
    );
}
