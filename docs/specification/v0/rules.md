# Rules

::: warning Draft
This version may still change before it is published.
:::

`rules.json` is a list of rules:

```json
[
  {
    "id": "food.modifier.required-has-choices",
    "strength": "craft",
    "target": "/items/*/modifiers/*",
    "check": "!self.required || size(self.choices) > 0",
    "says": "A required option offers at least one choice.",
    "origin": "reuse spike 2026-12-07: an order went out without the doneness the item requires"
  }
]
```

| Field      | Required | What it is                                                                       |
| ---------- | -------- | -------------------------------------------------------------------------------- |
| `id`       | yes      | The rule's id and the code of the problem it reports. It never changes.          |
| `strength` | yes      | `law`, `craft`, `practice` or `desire`; see below.                              |
| `target`   | yes      | Where the rule looks; see below.                                                 |
| `phase`    | no       | The phase the rule runs in, one the pack names. Defaults to the first.          |
| `check`    | yes      | A CEL expression that is `true` where the rule holds.                           |
| `says`     | yes      | What is wrong where the rule does not hold, in one plain sentence.              |
| `origin`   | yes      | Where the rule comes from: a specification, a law, or the failure it follows.   |

Ids are unique in a pack. An id SHOULD start with the pack id and a dot; a pack written from another specification
MAY keep that specification's codes, as the VPF pack keeps `step.id`. The id of every rule of a community pack MUST
start with the pack id and a dot (see [Ids](./packs#ids)).

## Strengths

| Strength   | Who changes the rule                     | Who may waive it at one place        |
| ---------- | ---------------------------------------- | ------------------------------------ |
| `law`      | The pack's maintainers, with review.     | Nobody.                              |
| `craft`    | The pack's maintainers, for everyone.    | Nobody.                              |
| `practice` | The pack's maintainers, for everyone.    | The owner of the work, on record.    |
| `desire`   | The person who approved it, in the plan. | The same person.                     |

Every problem reports the strength of its rule. A pack holds rules of strength `law`, `craft` and `practice`; rules of
strength `desire` come only from the [criteria](./criteria) of a wish. How a person waives a rule is in
[Waivers](./waivers).

## Targets

A target is a kind, written `pack:Kind`, or a pattern. A kind target checks the rule at every node located as that kind,
in the order they were located; the kind MUST be one of the pack's own or of a pack it depends on.

A pattern is a [JSON Pointer](https://www.rfc-editor.org/rfc/rfc6901) in which a segment `*` matches every item of a
list and every field of an object. The empty text is the whole file. `~1` stands for `/` and `~0` for `~`, and a
segment of digits selects an item of a list by its position.

The rule is checked once at every value its target selects: list items in order, object fields in the order of their
names. A target that selects nothing checks nothing.

## What a check reads

| Name     | What it is                                                                         |
| -------- | ---------------------------------------------------------------------------------- |
| `self`   | The value the target selected.                                                     |
| `root`   | The whole file.                                                                    |
| `index`  | The position in the last list a `*` matched, or `-1`.                              |
| `path`   | The texts the `*` segments matched, in order: a field name, or a position. For a kind, those of every locator that led to the node, outer first. |
| `kinds`  | Every kind of the packs of the check, written `pack:Kind`, sorted.                 |
| values   | Every value and graph of the pack and of the packs it depends on, by name.        |

A whole number in the file is a CEL `int`, unless it only fits a `uint`; any other number is a `double`.

The engine adds to the CEL standard library its standard extensions for strings, lists, sets, `cel.bind` and
comprehensions over two variables, and the [functions](./functions) of the verifier. There is no `now()` and no way
to reach a file or a network.

A check MUST give `true` or `false`. A check that gives anything else, or fails, is reported as the problem
`verifier.expression` at that place, so a rule can never pass in silence. The order in which a check sees the fields
of a map is not defined: a check MUST NOT depend on it.

## Problems at one place

A rule reports at most one problem at one place. Within a phase, every rule runs at every place it targets.
