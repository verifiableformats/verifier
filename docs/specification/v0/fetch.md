# Catalog and fetch

::: warning Draft
This version may still change before it is published.
:::

The engine reads packs from a folder and never reaches the network. `verify fetch` fills that folder: it takes from a
catalog the packs a file uses and the packs they depend on, proves each one is the archive the catalog names and was
built by the repository it names, and locks the folder so that a later check, offline, refuses a pack that changed.

## The catalog

A catalog MUST meet
[`verifier-catalog-0.schema.json`](https://verifiableformats.org/schema/verifier-catalog-0.schema.json). It lists each
version of each pack once:

```json
{
  "packs": [
    {
      "id": "maria.sushi",
      "version": "0.1.0",
      "says": "Sushi rolls and their rice.",
      "publisher": "maria",
      "official": false,
      "repository": "maria/vbf-pack-sushi",
      "commit": "4f0c2d9e8b7a6f5e4d3c2b1a09f8e7d6c5b4a392",
      "url": "https://github.com/maria/vbf-pack-sushi/releases/download/v0.1.0/maria.sushi-0.1.0.tar.gz",
      "sha256": "9b1f0c4e7d2a5b8c3f6e1d4a7b0c9e2f5a8d1c4b7e0f3a6d9c2b5e8f1a4d7c0b",
      "provenance": "https://github.com/maria/vbf-pack-sushi/releases/download/v0.1.0/maria.sushi-0.1.0.tar.gz.sigstore.json",
      "depends": { "food": "0.1.0" },
      "layer": "domain",
      "verifier": "0.1.0"
    }
  ]
}
```

- `id`, `version`, `says`, `depends` and `layer` are those of the pack's `pack.json`. Fetch refuses an archive whose
  pack differs from them.
- `publisher` is the GitHub account that publishes the pack, in small letters. A community pack's id MUST start with
  it, and its `repository` MUST belong to it. A pack whose id has no publisher MUST be `official`.
- `url` is the archive: one `.tar.gz` per version, with `pack.json` at its top, holding only folders and files.
  `sha256` is the digest of the archive.
- `provenance` is the Sigstore bundle of the archive's build provenance, as GitHub's artifact attestations make it.
- `verifier` is the lowest version of the verifier that reads the pack.
- An entry is never removed. A version that must no longer be fetched is marked `"yanked": true`.

The family's catalog is `https://verifiableformats.org/packs/index.json`.

## Fetch

`verify fetch FILE --pack FORMAT --into FOLDER` reads the packs the file uses through its format pack, adds the packs
the format pack depends on, and takes the entries of those packs and of every pack they depend on. `--use id@version`
names a pack directly, and `--catalog` gives another catalog, as a file or an https address.

Fetch refuses, and changes nothing in the folder for that pack, when:

- the catalog does not list a pack at the version asked, the version is yanked or needs a newer verifier, or two
  versions of one pack are asked for;
- the archive does not hash to the entry's `sha256`;
- the provenance does not verify against Sigstore's public trusted root, is not issued to a GitHub Actions workflow,
  does not name the archive as its subject, or was not built in the entry's `repository` at the entry's `commit`;
- the archive holds a link, a path that leaves the pack's folder, more than 4096 entries or more than 64 MiB;
- the pack it holds is not the pack the entry names.

Each pack is unpacked into `FOLDER/id@version`. A pack the folder already holds with the same archive is not fetched
again, and a pack the folder no longer needs is removed.

## The lock

Fetch writes `FOLDER/packs.lock`, which meets
[`verifier-lock-0.schema.json`](https://verifiableformats.org/schema/verifier-lock-0.schema.json): for each pack, its
repository, commit, address, the digest of its archive, the workflow that built it, and `sha256`, the digest of its
files as a report gives it.

When a folder of packs holds a `packs.lock`, a check that reads it MUST refuse to run when a locked pack is missing or
its files changed, or when the folder holds a pack the lock does not name.
