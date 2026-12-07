//! The schemas in schema/ are published by file name, and the crate embeds a copy of them so that it builds from its
//! published package. Each file is named as its $id, and the copies never drift from the originals.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

fn names(dir: &Path) -> BTreeSet<String> {
    fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect()
}

fn folders() -> (PathBuf, PathBuf) {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    (crate_dir.join("../../schema"), crate_dir.join("schema"))
}

#[test]
fn each_schema_is_named_as_its_id() {
    let (published, _) = folders();
    let found = names(&published);
    assert!(!found.is_empty());
    for name in found {
        let schema: serde_json::Value = serde_json::from_slice(&fs::read(published.join(&name)).unwrap()).unwrap();
        let id = schema["$id"].as_str().unwrap();
        assert_eq!(
            id,
            format!("https://verifiableformats.org/schema/{name}"),
            "schema/{name} declares another $id"
        );
    }
}

#[test]
fn the_embedded_schemas_are_the_published_ones() {
    let (published, embedded) = folders();
    assert_eq!(
        names(&published),
        names(&embedded),
        "crates/vf-verifier/schema/ and schema/ hold different files"
    );
    for name in names(&published) {
        assert_eq!(
            fs::read(published.join(&name)).unwrap(),
            fs::read(embedded.join(&name)).unwrap(),
            "crates/vf-verifier/schema/{name} differs from schema/{name}; copy it again",
        );
    }
}
