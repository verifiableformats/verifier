//! The documentation in docs/ is a section of verifiableformats.org: docs/section.mts lists its pages and schemas, and
//! every link between pages is relative. Each page it names exists, each schema in schema/ is served, and no relative
//! link points at a page that is missing.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn manifest() -> String {
    fs::read_to_string(root().join("docs/section.mts")).expect("docs/section.mts")
}

/// Every quoted value of a field, such as each `link: "…"`.
fn values(text: &str, field: &str) -> Vec<String> {
    let key = format!("{field}: \"");
    text.match_indices(&key)
        .map(|(at, _)| {
            let rest = &text[at + key.len()..];
            rest[..rest.find('"').expect("a closing quote")].to_owned()
        })
        .collect()
}

/// The Markdown file a link relative to `from` (a folder under docs/) is built from.
fn page(from: &Path, link: &str) -> PathBuf {
    let link = link.split('#').next().unwrap_or_default();
    let target = from.join(link);
    if link.is_empty() || link.ends_with('/') {
        target.join("index.md")
    } else {
        target.with_extension("md")
    }
}

fn markdown(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            markdown(&path, found);
        } else if path.extension().is_some_and(|ext| ext == "md") {
            found.push(path);
        }
    }
}

#[test]
fn the_section_names_itself_and_its_first_page() {
    let manifest = manifest();
    assert_eq!(values(&manifest, "name"), ["verifier"]);
    assert_eq!(values(&manifest, "repository"), ["verifiableformats/verifier"]);
    let index = fs::read_to_string(root().join("docs/index.md")).unwrap();
    assert!(
        index.contains("\n# What is the verifier?\n"),
        "docs/index.md has another title"
    );
}

#[test]
fn every_page_the_section_names_exists() {
    let docs = root().join("docs");
    let links = values(&manifest(), "link");
    assert!(links.contains(&String::new()), "the section has no first page");
    for link in links {
        assert!(
            !link.starts_with('/') && !link.contains(':'),
            "{link:?} is not relative to the section"
        );
        assert!(
            page(&docs, &link).is_file(),
            "the section names {link:?}, which has no page"
        );
    }
}

#[test]
fn the_section_serves_every_schema() {
    let manifest = manifest();
    let (_, list) = manifest.split_once("schemas: [").expect("a list of schemas");
    let listed: BTreeSet<String> = list[..list.find(']').expect("the end of the list")]
        .split(',')
        .map(|entry| entry.trim().trim_matches('"').to_owned())
        .filter(|entry| !entry.is_empty())
        .collect();
    let published: BTreeSet<String> = fs::read_dir(root().join("schema"))
        .unwrap()
        .map(|entry| format!("schema/{}", entry.unwrap().file_name().to_string_lossy()))
        .collect();
    assert_eq!(listed, published);
}

#[test]
fn every_relative_link_between_pages_resolves() {
    let docs = root().join("docs");
    let mut pages = Vec::new();
    markdown(&docs, &mut pages);
    assert_ne!(pages, Vec::<PathBuf>::new());
    for file in pages {
        let text = fs::read_to_string(&file).unwrap();
        for (at, _) in text.match_indices("](") {
            let rest = &text[at + 2..];
            let link = &rest[..rest.find(')').expect("a closing parenthesis")];
            if link.contains(':') || link.starts_with('#') {
                continue;
            }
            assert!(!link.starts_with('/'), "{}: {link} is not relative", file.display());
            let target = page(file.parent().unwrap(), link);
            assert!(target.is_file(), "{}: {link} has no page", file.display());
        }
    }
}
