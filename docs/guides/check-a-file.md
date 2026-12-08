# Check a file

The `verify` command checks a file against packs and ends with 1 when the file has a problem, so a script, a CI job or
a plan's step can use it as a proof.

## Install

The command is built from the source code, with [Rust](https://www.rust-lang.org/tools/install):

```sh
git clone https://github.com/verifiableformats/verifier
cargo install --path verifier/crates/vf-verifier-cli
```

## Check

Give the file and the pack of its format. When the file names other packs it uses, give the folder they are in:

```sh
verify check plan.vpf.json --pack packs/vpf
verify check menu.vbf.json --pack packs/core --packs packs
```

```text
$ verify check several-problems.vpf.json --pack packs/vpf
several-problems.vpf.json: 5 problems (vpf@1.1.0)
  step.id at /steps/0: An id is not 1 to 24 small letters, digits or -, or is asked or item.
  step.do at /steps/2: A step does not say what to do.
  ...
```

Each line gives the problem's code, where it is as a JSON Pointer, and what is wrong. `verify explain CODE --pack ...`
says more about a code. `--sarif report.sarif` also writes the report in
[SARIF 2.1.0](https://docs.oasis-open.org/sarif/sarif/v2.1.0/sarif-v2.1.0.html), which code review tools show beside the
file.

## Criteria and waivers

The [criteria](../specification/v0/criteria) are the rules of one request, approved by the person who asked.
[Waivers](../specification/v0/waivers) set aside a good practice at one place, on the record:

```sh
verify check criteria.json --as criteria
verify check menu.vbf.json --pack packs/core --packs packs --criteria criteria.json --waivers waivers.json
```

## In a VPF plan

A step is proven by the command. When the file has a problem, the lines go back to the agent that built it, which
fixes the file and tries again:

```json
{ "by": "algorithm", "run": "verify check menu.vbf.json --pack packs/core --packs packs --criteria criteria.json" }
```

## Write a pack

A pack is a folder with `pack.json`, `rules.json` and examples that must pass or fail. `verify test-pack packs/my-pack`
runs its examples. The [specification](../specification/v0/packs) describes every field.
