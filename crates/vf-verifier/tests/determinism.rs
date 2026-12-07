//! The same file and the same packs always give the same report, byte for byte.

use std::fs;
use std::path::{Path, PathBuf};

use vf_verifier::{Pack, check, sarif};

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn reports_and_digests_repeat_exactly() {
    let dir = repository().join("packs/vpf");
    let first = Pack::load(&dir).unwrap();
    let second = Pack::load(&dir).unwrap();
    assert_eq!(first.sha256(), second.sha256());
    for folder in ["pass", "fail"] {
        for entry in fs::read_dir(dir.join("examples").join(folder)).unwrap() {
            let path = entry.unwrap().path();
            let text = fs::read_to_string(&path).unwrap();
            let one = check(&text, std::slice::from_ref(&first));
            let two = check(&text, std::slice::from_ref(&second));
            assert_eq!(one.to_json(), two.to_json(), "{}", path.display());
            let name = path.display().to_string();
            assert_eq!(sarif(&[(&name, &one)]).to_string(), sarif(&[(&name, &two)]).to_string());
        }
    }
}
