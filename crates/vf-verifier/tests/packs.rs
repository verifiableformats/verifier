//! Every pack in packs/ proves itself with its own examples, finding the packs it depends on in packs/.

use std::fs;
use std::path::{Path, PathBuf};

use vf_verifier::{Library, Pack};

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn every_pack_passes_its_own_examples() {
    let library = Library::load(repository().join("packs")).unwrap();
    let mut tested = 0;
    for entry in fs::read_dir(repository().join("packs")).unwrap() {
        let dir = entry.unwrap().path();
        let pack = Pack::load(&dir).unwrap();
        let outcomes = pack.test(&dir, &library).unwrap();
        assert!(!outcomes.is_empty(), "{} has no example", pack.id());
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
            "{}: {} of {} examples failed:\n{}",
            pack.id(),
            failures.len(),
            outcomes.len(),
            failures.join("\n")
        );
        tested += 1;
    }
    assert!(tested > 0);
}

#[test]
fn the_vpf_pack_has_every_vpf_conformance_case() {
    let dir = repository().join("packs/vpf");
    let outcomes = Pack::load(&dir).unwrap().test(&dir, &Library::default()).unwrap();
    assert_eq!(outcomes.len(), 218);
    assert_eq!(
        outcomes.iter().filter(|outcome| outcome.expected.is_empty()).count(),
        56
    );
}
