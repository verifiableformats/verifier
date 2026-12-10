# Verifier

A deterministic engine that checks files against packs of rules, for the
[Verifiable Formats](https://github.com/verifiableformats) family.

A pack holds the knowledge of a domain as data: a JSON Schema the file must meet, values and graphs computed from the
file, and rules written in the [Common Expression Language](https://cel.dev) (CEL), each with a strength, a plain
sentence and an origin. The engine knows no domain. It checks a file with packs and reports every problem with a code
that never changes and a JSON Pointer to where it is. The same file and the same packs always give the same report.

| Crate                                          | What it is                                     |
| ---------------------------------------------- | ---------------------------------------------- |
| [`vf-verifier`](crates/vf-verifier)            | The engine, as a library. Builds to WebAssembly. |
| [`vf-verifier-cli`](crates/vf-verifier-cli)    | The `verify` command.                          |

## The command

```sh
cargo install --path crates/vf-verifier-cli
verify check plan.vpf.json --pack packs/vpf            # ends with 1 when a file has a problem
verify check plan.vpf.json --pack packs/vpf --sarif report.sarif
verify check menu.json --pack packs/core --packs packs # find the packs the file uses in packs/
verify check menu.json --pack packs/core --packs packs --criteria criteria.json --waivers waivers.json
verify check criteria.json --as criteria              # is it a valid criteria file?
verify fetch menu.json --pack packs/core --into .packs # fetch, prove and lock the packs the file uses
verify test-pack packs/vpf                             # run a pack's own examples
verify explain step.when --pack packs/vpf              # what a problem code means
```

```text
$ verify check several-problems.vpf.json --pack packs/vpf
several-problems.vpf.json: 5 problems (vpf@1.1.0)
  step.id at /steps/0: An id is not 1 to 24 small letters, digits or -, or is asked or item.
  step.do at /steps/2: A step does not say what to do.
  ...
```

In a [VPF](https://verifiableplanformat.org) plan, the verifier is a proof by command:

```json
{ "by": "algorithm", "run": "verify check menu.json --pack packs/core --packs packs --sarif reports/menu.sarif" }
```

## The library

```rust
let pack = vf_verifier::Pack::load("packs/vpf")?;
let report = vf_verifier::check(&std::fs::read_to_string("plan.vpf.json")?, &[pack]);
for problem in &report.problems {
    println!("{} at {}: {}", problem.code, problem.location, problem.says);
}
```

## Packs

| Pack                   | What it checks                                                                   |
| ---------------------- | -------------------------------------------------------------------------------- |
| [`vpf`](packs/vpf)     | Plans in the Verifiable Plan Format 1.1. It passes all 218 VPF conformance cases. |

The format of a pack, of its rules and of the report is in [`docs/specification/v0`](docs/specification/v0/index.md),
with the JSON Schemas in [`schema/`](schema).

## Development

```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --all --check
```

`conformance/` holds the engine's own cases: small packs and files with the exact problems each must give.
`packs/vpf` copies its schema and examples from the [vpf](https://github.com/verifiableformats/vpf) repository at the
commit its `pack.json` names; the CI compares the copy with that commit.

## License

The code, schemas and packs are licensed under the [Apache License 2.0](LICENSE). The specification text is licensed
under [CC BY 4.0](LICENSE-DOCS).
