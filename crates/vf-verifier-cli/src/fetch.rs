//! `verify fetch`: takes from a catalog the packs a file uses and the packs they depend on, proves each archive is
//! the one the catalog names and was built by its repository, unpacks it, and locks the folder.
//!
//! The engine chooses the entries and checks the lock; this module is the only part of the verifier that reaches
//! the network.

use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use sha2::{Digest, Sha256};
use sigstore_verify::trust_root::{SigstoreInstance, TrustedRoot};
use sigstore_verify::types::{Bundle, Sha256Hash};
use sigstore_verify::{VerificationPolicy, crypto::FulcioCiClaims};
use vf_verifier::{Catalog, Entry, LOCK_FILE, Library, Lock, Locked, Pack};

/// Where the family's catalog is.
pub(crate) const CATALOG: &str = "https://verifiableformats.org/packs/index.json";

/// The issuer of the identity tokens of GitHub Actions.
const GITHUB_ACTIONS: &str = "https://token.actions.githubusercontent.com";

/// The most an archive, a bundle or a catalog may weigh.
const MAX_DOWNLOAD: u64 = 16 * 1024 * 1024;
/// The most the files of one archive may weigh once unpacked, and how many entries it may hold.
const MAX_UNPACKED: u64 = 64 * 1024 * 1024;
const MAX_ENTRIES: usize = 4096;

/// What fetches bytes from an address.
pub(crate) trait Web {
    fn get(&self, url: &str) -> Result<Vec<u8>, String>;
}

/// What proves that an archive was built by the repository and commit its entry names, and gives the workflow that
/// built it.
pub(crate) trait Provenance {
    fn builder(&self, entry: &Entry, bundle: &[u8]) -> Result<String, String>;
}

/// HTTPS through the system's trusted certificates.
pub(crate) struct Https(ureq::Agent);

impl Https {
    pub(crate) fn new() -> Self {
        let tls = ureq::tls::TlsConfig::builder()
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build();
        let config = ureq::Agent::config_builder()
            .tls_config(tls)
            .https_only(true)
            .timeout_global(Some(Duration::from_secs(60)))
            .user_agent(concat!("vf-verifier/", env!("CARGO_PKG_VERSION")))
            .build();
        Self(config.into())
    }
}

impl Web for Https {
    fn get(&self, url: &str) -> Result<Vec<u8>, String> {
        let mut response = self.0.get(url).call().map_err(|error| format!("{url}: {error}"))?;
        response
            .body_mut()
            .with_config()
            .limit(MAX_DOWNLOAD)
            .read_to_vec()
            .map_err(|error| format!("{url}: {error}"))
    }
}

/// GitHub's build provenance, signed through Sigstore's public instance.
pub(crate) struct Sigstore;

impl Provenance for Sigstore {
    fn builder(&self, entry: &Entry, bundle: &[u8]) -> Result<String, String> {
        let fail = |what: &str, error: &dyn std::fmt::Display| format!("{}: {what}: {error}", entry.name());
        let bundle: Bundle = serde_json::from_slice(bundle).map_err(|error| fail("not a Sigstore bundle", &error))?;
        let root = TrustedRoot::from_embedded(SigstoreInstance::PublicGood)
            .map_err(|error| fail("the Sigstore trusted root", &error))?;
        let digest = Sha256Hash::from_hex(&entry.sha256).map_err(|error| fail("the digest", &error))?;
        let policy = VerificationPolicy::any_identity().require_issuer(GITHUB_ACTIONS);
        let result = sigstore_verify::verify(digest, &bundle, &policy, &root)
            .map_err(|error| fail("the provenance does not verify", &error))?;
        let certificate = result
            .certificate()
            .ok_or_else(|| format!("{}: the provenance has no signing certificate", entry.name()))?;
        built_by(entry, &certificate.ci_claims)
    }
}

/// The workflow that built an archive, when its signing certificate says it ran in the entry's repository at the
/// entry's commit.
fn built_by(entry: &Entry, claims: &FulcioCiClaims) -> Result<String, String> {
    let repository = format!("https://github.com/{}", entry.repository);
    let source = claims.source_repository_uri.as_deref().unwrap_or_default();
    if !source.eq_ignore_ascii_case(&repository) {
        return Err(format!(
            "{}: the archive was built from {}, not {repository}",
            entry.name(),
            if source.is_empty() {
                "an unnamed repository"
            } else {
                source
            }
        ));
    }
    let commit = claims.source_repository_digest.as_deref().unwrap_or_default();
    if commit != entry.commit {
        return Err(format!(
            "{}: the archive was built from commit {}, not {}",
            entry.name(),
            if commit.is_empty() { "unnamed" } else { commit },
            entry.commit
        ));
    }
    claims
        .build_signer_uri
        .clone()
        .filter(|builder| builder.starts_with("https://github.com/"))
        .ok_or_else(|| format!("{}: the provenance names no workflow on GitHub", entry.name()))
}

/// Fetches packs into a folder.
pub(crate) struct Fetch<'a> {
    pub(crate) web: &'a dyn Web,
    pub(crate) provenance: &'a dyn Provenance,
    pub(crate) verifier: &'a str,
}

impl Fetch<'_> {
    /// Reads a catalog from an https address or a file.
    pub(crate) fn catalog(&self, source: &str) -> Result<Catalog, String> {
        let bytes = if source.starts_with("https://") {
            self.web.get(source)?
        } else if source.contains("://") {
            return Err(format!("{source}: a catalog is a file or an https address"));
        } else {
            fs::read(source).map_err(|error| format!("{source}: {error}"))?
        };
        Catalog::from_bytes(&bytes).map_err(|error| format!("{source}: {error}"))
    }

    /// Fetches the packs asked for, and the packs they depend on, into `into`, and locks it. A pack already there
    /// with the archive its entry names is kept; a pack the folder no longer needs is removed.
    pub(crate) fn run(&self, catalog: &Catalog, asked: &[(String, String)], into: &Path) -> Result<Lock, String> {
        let entries = catalog
            .resolve(asked, self.verifier)
            .map_err(|error| error.to_string())?;
        fs::create_dir_all(into).map_err(|error| format!("{}: {error}", into.display()))?;
        let lock_path = into.join(LOCK_FILE);
        let before = if lock_path.is_file() {
            let bytes = fs::read(&lock_path).map_err(|error| format!("{}: {error}", lock_path.display()))?;
            Lock::from_bytes(&bytes).map_err(|error| error.to_string())?
        } else {
            Lock::default()
        };
        let mut locked = Vec::with_capacity(entries.len());
        for entry in &entries {
            let kept = before
                .packs()
                .iter()
                .find(|old| old.id == entry.id && old.version == entry.version && old.archive == entry.sha256);
            match kept {
                Some(old) if folder(into, entry).is_dir() => locked.push(old.clone()),
                _ => locked.push(self.one(entry, into)?),
            }
        }
        for old in before.packs() {
            if !locked.iter().any(|now| now.id == old.id && now.version == old.version) {
                let stale = into.join(format!("{}@{}", old.id, old.version));
                if stale.is_dir() {
                    fs::remove_dir_all(&stale).map_err(|error| format!("{}: {error}", stale.display()))?;
                }
            }
        }
        let lock = Lock::new(locked);
        fs::write(&lock_path, lock.to_bytes()).map_err(|error| format!("{}: {error}", lock_path.display()))?;
        Library::load(into).map_err(|error| error.to_string())?;
        Ok(lock)
    }

    /// Fetches, proves and unpacks one pack.
    fn one(&self, entry: &Entry, into: &Path) -> Result<Locked, String> {
        let archive = self.web.get(&entry.url)?;
        let digest = hex(&Sha256::digest(&archive));
        if digest != entry.sha256 {
            return Err(format!(
                "{}: the archive hashes to {digest}, and the catalog says {}",
                entry.name(),
                entry.sha256
            ));
        }
        let bundle = self.web.get(&entry.provenance)?;
        let builder = self.provenance.builder(entry, &bundle)?;

        let staging = into.join(format!(".fetch-{}@{}", entry.id, entry.version));
        if staging.exists() {
            fs::remove_dir_all(&staging).map_err(|error| format!("{}: {error}", staging.display()))?;
        }
        let unpacked = unpack(&archive, &staging).and_then(|()| {
            let pack = Pack::load(&staging).map_err(|error| format!("{}: {error}", entry.name()))?;
            same(entry, &pack)?;
            Ok(pack)
        });
        let pack = match unpacked {
            Ok(pack) => pack,
            Err(error) => {
                let _ = fs::remove_dir_all(&staging);
                return Err(error);
            }
        };
        let target = folder(into, entry);
        if target.exists() {
            fs::remove_dir_all(&target).map_err(|error| format!("{}: {error}", target.display()))?;
        }
        fs::rename(&staging, &target).map_err(|error| format!("{}: {error}", target.display()))?;
        Ok(Locked {
            id: entry.id.clone(),
            version: entry.version.clone(),
            repository: entry.repository.clone(),
            commit: entry.commit.clone(),
            url: entry.url.clone(),
            archive: entry.sha256.clone(),
            sha256: pack.sha256().to_owned(),
            builder,
        })
    }
}

fn folder(into: &Path, entry: &Entry) -> PathBuf {
    into.join(entry.name())
}

/// The pack an archive holds must be the one its entry names.
fn same(entry: &Entry, pack: &Pack) -> Result<(), String> {
    if pack.id() != entry.id || pack.version() != entry.version {
        return Err(format!(
            "{}: the archive holds {}@{}",
            entry.name(),
            pack.id(),
            pack.version()
        ));
    }
    if pack.depends() != &entry.depends || pack.layer() != entry.layer {
        return Err(format!(
            "{}: the pack's depends or layer differ from its catalog entry",
            entry.name()
        ));
    }
    Ok(())
}

/// Unpacks a gzip tar archive into a new folder: only folders and plain files, every path inside the folder, within
/// the limits of size and count.
fn unpack(archive: &[u8], into: &Path) -> Result<(), String> {
    let fail = |error: &dyn std::fmt::Display| format!("the archive cannot be unpacked: {error}");
    fs::create_dir_all(into).map_err(|error| fail(&error))?;
    let gzip = flate2::read::GzDecoder::new(archive).take(MAX_UNPACKED);
    let mut tar = tar::Archive::new(gzip);
    let mut count = 0;
    for entry in tar.entries().map_err(|error| fail(&error))? {
        let mut entry = entry.map_err(|error| fail(&error))?;
        count += 1;
        if count > MAX_ENTRIES {
            return Err(fail(&format!("it holds more than {MAX_ENTRIES} entries")));
        }
        let path = entry.path().map_err(|error| fail(&error))?.into_owned();
        let mut relative = PathBuf::new();
        for component in path.components() {
            match component {
                Component::Normal(part) => relative.push(part),
                Component::CurDir => {}
                _ => return Err(fail(&format!("{} leaves the pack's folder", path.display()))),
            }
        }
        let target = into.join(&relative);
        match entry.header().entry_type() {
            tar::EntryType::Directory => fs::create_dir_all(&target).map_err(|error| fail(&error))?,
            tar::EntryType::Regular => {
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent).map_err(|error| fail(&error))?;
                }
                let mut bytes = Vec::new();
                entry.read_to_end(&mut bytes).map_err(|error| fail(&error))?;
                fs::write(&target, bytes).map_err(|error| fail(&error))?;
            }
            tar::EntryType::XGlobalHeader | tar::EntryType::XHeader => {}
            other => {
                return Err(fail(&format!(
                    "{} is a {other:?}, not a file or a folder",
                    path.display()
                )));
            }
        }
    }
    Ok(())
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut text, byte| {
            let _ = write!(text, "{byte:02x}");
            text
        })
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    use serde_json::json;

    use super::*;

    /// Addresses and what they answer, and every address asked.
    #[derive(Default)]
    struct Fake {
        answers: BTreeMap<String, Vec<u8>>,
        asked: RefCell<Vec<String>>,
    }

    impl Web for Fake {
        fn get(&self, url: &str) -> Result<Vec<u8>, String> {
            self.asked.borrow_mut().push(url.to_owned());
            self.answers.get(url).cloned().ok_or_else(|| format!("{url}: 404"))
        }
    }

    /// Provenance that holds when the bundle is the text "good".
    struct Trusting;

    impl Provenance for Trusting {
        fn builder(&self, entry: &Entry, bundle: &[u8]) -> Result<String, String> {
            if bundle == b"good" {
                Ok(format!(
                    "https://github.com/{}/.github/workflows/release.yml@refs/tags/v1",
                    entry.repository
                ))
            } else {
                Err(format!("{}: the provenance does not verify", entry.name()))
            }
        }
    }

    fn archive(files: &[(&str, &[u8])], link: Option<&str>) -> Vec<u8> {
        let gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        let mut tar = tar::Builder::new(gzip);
        for (path, bytes) in files {
            let mut header = tar::Header::new_gnu();
            header.set_size(bytes.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            tar.append_data(&mut header, path, *bytes).unwrap();
        }
        if let Some(target) = link {
            let mut header = tar::Header::new_gnu();
            header.set_entry_type(tar::EntryType::Symlink);
            header.set_size(0);
            header.set_cksum();
            tar.append_link(&mut header, "rules.json", target).unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap()
    }

    fn pack_files(id: &str, depends: &serde_json::Value) -> Vec<u8> {
        let manifest = json!({"id": id, "version": "0.1.0", "says": "x", "depends": depends}).to_string();
        archive(&[("pack.json", manifest.as_bytes()), ("rules.json", b"[]")], None)
    }

    fn entry(id: &str, bytes: &[u8], depends: &serde_json::Value) -> serde_json::Value {
        json!({
            "id": id, "version": "0.1.0", "says": "x", "publisher": "verifiableformats", "official": true,
            "repository": format!("verifiableformats/vbf-pack-{id}"), "commit": "c".repeat(40),
            "url": format!("https://example.org/{id}.tar.gz"), "sha256": hex(&Sha256::digest(bytes)),
            "provenance": format!("https://example.org/{id}.sigstore.json"), "depends": depends, "verifier": "0.1.0"
        })
    }

    fn world(packs: &[(&str, Vec<u8>, serde_json::Value)]) -> (Fake, Catalog) {
        let mut web = Fake::default();
        let mut entries = Vec::new();
        for (id, bytes, depends) in packs {
            web.answers
                .insert(format!("https://example.org/{id}.tar.gz"), bytes.clone());
            web.answers
                .insert(format!("https://example.org/{id}.sigstore.json"), b"good".to_vec());
            entries.push(entry(id, bytes, depends));
        }
        let catalog = Catalog::from_bytes(json!({ "packs": entries }).to_string().as_bytes()).unwrap();
        (web, catalog)
    }

    fn asked(id: &str) -> Vec<(String, String)> {
        vec![(id.to_owned(), "0.1.0".to_owned())]
    }

    #[test]
    fn a_fetch_unpacks_the_packs_and_their_dependencies_and_locks_the_folder() {
        let food = pack_files("food", &json!({"core": "0.1.0"}));
        let core = pack_files("core", &json!({}));
        let (web, catalog) = world(&[("food", food, json!({"core": "0.1.0"})), ("core", core, json!({}))]);
        let dir = tempfile::tempdir().unwrap();
        let fetch = Fetch {
            web: &web,
            provenance: &Trusting,
            verifier: "0.1.0",
        };
        let lock = fetch.run(&catalog, &asked("food"), dir.path()).unwrap();

        let ids: Vec<&str> = lock.packs().iter().map(|locked| locked.id.as_str()).collect();
        assert_eq!(ids, ["core", "food"]);
        assert!(
            lock.packs()[1]
                .builder
                .ends_with("/vbf-pack-food/.github/workflows/release.yml@refs/tags/v1")
        );
        assert!(dir.path().join("food@0.1.0/pack.json").is_file());
        let library = Library::load(dir.path()).unwrap();
        assert!(library.get("core", "0.1.0").is_some());

        web.asked.borrow_mut().clear();
        fetch.run(&catalog, &asked("food"), dir.path()).unwrap();
        assert_eq!(
            *web.asked.borrow(),
            Vec::<String>::new(),
            "a locked pack is not fetched again"
        );

        fetch.run(&catalog, &asked("core"), dir.path()).unwrap();
        assert!(
            !dir.path().join("food@0.1.0").exists(),
            "a pack no longer needed is removed"
        );
    }

    #[test]
    fn a_fetch_refuses_an_archive_that_is_not_the_one_named_or_not_proven() {
        let core = pack_files("core", &json!({}));
        let (mut web, catalog) = world(&[("core", core, json!({}))]);
        let dir = tempfile::tempdir().unwrap();
        let fetch = |web: &Fake| {
            Fetch {
                web,
                provenance: &Trusting,
                verifier: "0.1.0",
            }
            .run(&catalog, &asked("core"), dir.path())
        };

        web.answers
            .insert("https://example.org/core.sigstore.json".into(), b"forged".to_vec());
        assert_eq!(fetch(&web).unwrap_err(), "core@0.1.0: the provenance does not verify");

        web.answers.insert(
            "https://example.org/core.tar.gz".into(),
            pack_files("core", &json!({"x": "0.1.0"})),
        );
        assert!(
            fetch(&web)
                .unwrap_err()
                .starts_with("core@0.1.0: the archive hashes to ")
        );
        assert!(!dir.path().join("core@0.1.0").exists());
    }

    #[test]
    fn a_fetch_refuses_an_archive_that_holds_another_pack() {
        let other = pack_files("app", &json!({}));
        let (web, catalog) = world(&[("core", other, json!({}))]);
        let dir = tempfile::tempdir().unwrap();
        let error = Fetch {
            web: &web,
            provenance: &Trusting,
            verifier: "0.1.0",
        }
        .run(&catalog, &asked("core"), dir.path())
        .unwrap_err();
        assert_eq!(error, "core@0.1.0: the archive holds app@0.1.0");
        assert!(!dir.path().join(".fetch-core@0.1.0").exists());
    }

    #[test]
    fn an_archive_holds_only_files_and_folders_inside_the_pack() {
        let dir = tempfile::tempdir().unwrap();
        let link = archive(&[("pack.json", b"{}")], Some("/etc/passwd"));
        assert!(
            unpack(&link, &dir.path().join("a"))
                .unwrap_err()
                .contains("not a file or a folder")
        );

        let mut escape = tar::Builder::new(flate2::write::GzEncoder::new(
            Vec::new(),
            flate2::Compression::default(),
        ));
        let mut header = tar::Header::new_gnu();
        header.set_size(1);
        let name = b"../evil.json";
        header.as_old_mut().name[..name.len()].copy_from_slice(name);
        header.set_cksum();
        escape.append(&header, &b"x"[..]).unwrap();
        let escape = escape.into_inner().unwrap().finish().unwrap();
        assert!(
            unpack(&escape, &dir.path().join("b"))
                .unwrap_err()
                .contains("leaves the pack's folder")
        );
        assert!(!dir.path().join("evil.json").exists());

        let nested = archive(&[("./kinds/Roll.schema.json", b"{}"), ("pack.json", b"{}")], None);
        unpack(&nested, &dir.path().join("c")).unwrap();
        assert!(dir.path().join("c/kinds/Roll.schema.json").is_file());
    }

    #[test]
    fn the_provenance_must_name_the_repository_and_commit_of_the_entry() {
        let catalog = world(&[("food", Vec::new(), json!({}))]).1;
        let entry = catalog.get("food", "0.1.0").unwrap();
        let mut claims = FulcioCiClaims::default();
        claims.source_repository_uri = Some("https://github.com/verifiableformats/vbf-pack-food".into());
        claims.source_repository_digest = Some("c".repeat(40));
        claims.build_signer_uri =
            Some("https://github.com/verifiableformats/vbf-pack/.github/workflows/release.yml@refs/heads/main".into());
        assert_eq!(
            built_by(entry, &claims).unwrap(),
            claims.build_signer_uri.clone().unwrap()
        );

        let mut elsewhere = claims.clone();
        elsewhere.source_repository_uri = Some("https://github.com/joao/vbf-pack-food".into());
        assert_eq!(
            built_by(entry, &elsewhere).unwrap_err(),
            "food@0.1.0: the archive was built from https://github.com/joao/vbf-pack-food, not https://github.com/verifiableformats/vbf-pack-food"
        );
        let mut later = claims.clone();
        later.source_repository_digest = Some("d".repeat(40));
        assert!(
            built_by(entry, &later)
                .unwrap_err()
                .contains("was built from commit dddd")
        );
        let mut unnamed = claims;
        unnamed.build_signer_uri = None;
        assert_eq!(
            built_by(entry, &unnamed).unwrap_err(),
            "food@0.1.0: the provenance names no workflow on GitHub"
        );
    }
}
