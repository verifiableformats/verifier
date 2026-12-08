# Waivers

::: warning Draft
This version may still change before it is published.
:::

A waiver is a person's record that a rule does not hold at one place of their work, and that they accept it. It names
the rule, the place, who decided, why and when. Waivers live with the work, in a file of their own, never in a pack.

```json
{
  "waivers": [
    {
      "rule": "food.item.photo",
      "at": "/parts/3",
      "by": "Ana Souza",
      "why": "The kitchen has no photo of this dish yet.",
      "when": "2026-12-08"
    }
  ]
}
```

A waivers file MUST meet
[`verifier-waivers-0.schema.json`](https://github.com/verifiableformats/verifier/blob/main/schema/verifier-waivers-0.schema.json).

| Field  | What it is                                                                    |
| ------ | ----------------------------------------------------------------------------- |
| `rule` | The code of the rule waived.                                                  |
| `at`   | The place, as a JSON Pointer; the empty text is the whole file.              |
| `by`   | Who waived it.                                                                |
| `why`  | Why, in plain words.                                                          |
| `when` | The day it was waived, written `YYYY-MM-DD`. It MUST be a day that exists.    |

## Who may waive what

Only rules of strength `practice` or `desire` can be waived (see [Rules](./rules#strengths)). A rule of strength `law`
or `craft` holds for everyone: when it does not fit a real case, its pack changes, for everyone.

`verify check --waivers waivers.json` applies the waivers:

- A problem whose code and location equal a waiver's `rule` and `at`, of a rule that can be waived, is **waived**. It
  stays in the report with its waiver, and it does not fail the file.
- A waived problem does not stop the pack's later phases.
- A waiver that names a rule of strength `law` or `craft`, a code of the engine, or no rule of the packs or criteria of
  the check, is refused: the check reports `verifier.waiver` at its place, whether or not the rule holds there.
- A waiver that matches no problem changes nothing. The report lists it as unused, so stale waivers are seen.

`verify check waivers.json --as waivers` checks a waivers file on its own.

The engine never writes a waiver. Who may add one is for the application that keeps the work to decide: the agent that
builds the work MUST NOT.
