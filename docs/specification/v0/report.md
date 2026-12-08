# Report

::: warning Draft
This version may still change before it is published.
:::

A check gives a report:

```json
{
  "verifier": "0.1.0",
  "sha256": "the SHA-256 of the file checked",
  "packs": [{ "id": "vpf", "version": "1.1.0", "sha256": "the pack's digest" }],
  "criteria": "the SHA-256 of the criteria file, when there is one",
  "waivers": { "sha256": "the SHA-256 of the waivers file", "unused": [] },
  "passed": false,
  "problems": [
    {
      "code": "step.id",
      "pack": "vpf",
      "strength": "craft",
      "location": "/steps/0",
      "says": "An id is not 1 to 24 small letters, digits or -, or is asked or item."
    }
  ]
}
```

A problem has a `code` that never changes, the `pack` that found it, the `strength` of its rule, a `location` as a JSON
Pointer (the empty text is the whole file), the sentence the rule `says` and, at times, a `detail`. A problem a person [waived](./waivers) also has
the waiver, as `waived`. Problems come in the order the packs, phases, rules and places were checked.

A report has `passed: true` when every problem, if any, is waived. `waivers.unused` lists the waivers that matched no
problem.

## Codes of the engine

| Code                  | When                                                                       |
| --------------------- | -------------------------------------------------------------------------- |
| `verifier.expression` | A rule, value or graph cannot be evaluated, or a check is not true or false. |
| `verifier.json`       | The file is not JSON and the pack has no shape to report it.               |
| `verifier.pack`       | A pack the check needs is missing or does not fit; see [Packs](./packs#uses-and-depends). |
| `verifier.kind`       | The file gives a node a kind that no pack of the check declares.           |
| `verifier.waiver`     | A waiver names no rule of the check, or a rule of strength `law` or `craft`. |

## SARIF

`verify check --format sarif` and `--sarif <file>` write a [SARIF 2.1.0](https://docs.oasis-open.org/sarif/sarif/v2.1.0/sarif-v2.1.0.html)
log with one run:

- `tool.driver.rules` has one descriptor per code found, with its sentence and, in `properties`, its pack and strength.
- `artifacts` has one entry per file checked, with its SHA-256.
- `results` has one result per problem, at level `error`. Its location is the file, with the JSON Pointer as a logical
  location of kind `element`. A waived problem has one suppression of kind `external` and status `accepted`, with the
  waiver's reason as its `justification` and who and when in its `properties`.
- `properties.packs` lists every pack used, by id, version and digest.

## Plain words

`verify check` prints, for each file, whether it passes, and each problem as its code, where it is and what it says,
followed by its waiver when it has one, and then each unused waiver:

```text
plan.vpf.json: 2 problems (vpf@1.1.0)
  step.id at /steps/0: An id is not 1 to 24 small letters, digits or -, or is asked or item.
  proof.missing at /steps/0: A step an agent does has no proof, or only proofs for one answer of a choice.
```

The command ends with 0 when every file passes, 1 when a file has a problem, and 2 when it cannot check, such as when a
pack cannot be read. A VPF plan uses it as a proof by command: the step is proved when the command ends with 0.
