//! The crate embeds a copy of the schemas in schema/, so that it builds from its published package. The copies must
//! not drift from the originals.

use std::fs;
use std::path::Path;

#[test]
fn the_embedded_schemas_are_the_published_ones() {
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for name in ["pack.schema.json", "rules.schema.json"] {
        assert_eq!(
            fs::read(repository.join("schema").join(name)).unwrap(),
            fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("schema").join(name)).unwrap(),
            "crates/vf-verifier/schema/{name} differs from schema/{name}; copy it again",
        );
    }
}
