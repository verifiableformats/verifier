# Examples

::: warning Draft
This version may still change before it is published.
:::

A pack proves itself with files that must pass and files that must fail. They live in its `examples/` folder:

```text
examples/
├── cases.json
├── pass/          files that must pass
└── fail/          files that must fail
```

`cases.json` lists every file once:

```json
{
  "description": "What the cases are about.",
  "cases": [
    { "file": "pass/menu.json", "valid": true, "note": "A menu with one item." },
    { "file": "fail/no-choice.json", "valid": false, "problems": ["food.modifier.required-has-choices"], "note": "Why it exists." }
  ]
}
```

- A case with `valid: true` lists no problem, and its file MUST pass.
- A case with `valid: false` lists its problems, and checking its file MUST give **exactly** those problem codes,
  no more and no fewer.
- A file under `pass/` has a valid case, a file under `fail/` an invalid one, and every file in those folders has a
  case.

`verify test-pack <folder> --packs <library>` runs a pack's examples, finding the packs they use and the packs it
depends on in the library folder, and ends with 0 only when every case gives what it says. A pack's CI SHOULD run it on
every change.

A suite of many packs, such as a format's conformance cases, uses the same file. Each case MAY name the `pack` to check
its file with, and the `criteria` and `waivers` files to check it with; every path is relative to the folder of
`cases.json`. `verify test cases.json --packs <folder>` runs
it, with that folder as the library as well.

## When practice finds a failure

A failure found in real use becomes a file under `fail/`, the smallest one that shows it, with a case that names the
problem the pack must report. The rule that catches it is added with an `origin` that names the failure, and the pack
gets a new version. From then on, no file passes with that mistake.
