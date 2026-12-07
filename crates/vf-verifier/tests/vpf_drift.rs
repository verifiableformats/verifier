//! The VPF pack's schema and examples are a copy of the vpf repository at the commit pack.json names. This test
//! compares them with a checkout of that commit, given by the environment variable `VPF_REPO`; the CI runs it.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn json(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

#[test]
#[ignore = "needs a checkout of the vpf repository in VPF_REPO"]
fn the_vpf_pack_matches_its_source() {
    let vpf = PathBuf::from(std::env::var("VPF_REPO").expect("VPF_REPO names a checkout of the vpf repository"));
    let pack = repository().join("packs/vpf");

    assert_eq!(
        fs::read(pack.join("plan.schema.json")).unwrap(),
        fs::read(vpf.join("schema/vpf-1.1.schema.json")).unwrap(),
        "plan.schema.json differs from the VPF schema",
    );

    let ours: BTreeMap<String, Value> = json(&pack.join("examples/cases.json"))["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|case| {
            (
                case["file"].as_str().unwrap().rsplit('/').next().unwrap().to_owned(),
                case.clone(),
            )
        })
        .collect();
    let theirs = json(&vpf.join("conformance/cases.json"));
    let theirs = theirs["cases"].as_array().unwrap();
    assert_eq!(ours.len(), theirs.len(), "the number of cases differs");
    for case in theirs {
        let name = case["plan"].as_str().unwrap();
        let mine = ours
            .get(name)
            .unwrap_or_else(|| panic!("{name} is missing from the pack"));
        assert_eq!(mine["valid"], case["valid"], "{name}: valid differs");
        assert_eq!(mine["note"], case["note"], "{name}: note differs");
        let reasons = case.get("reasons").cloned().unwrap_or(Value::Array(Vec::new()));
        let problems = mine.get("problems").cloned().unwrap_or(Value::Array(Vec::new()));
        assert_eq!(problems, reasons, "{name}: problems differ");
        assert_eq!(
            fs::read(pack.join("examples").join(mine["file"].as_str().unwrap())).unwrap(),
            fs::read(vpf.join("conformance/plans").join(name)).unwrap(),
            "{name}: the file differs",
        );
    }
}
