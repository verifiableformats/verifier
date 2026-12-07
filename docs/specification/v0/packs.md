# Packs

::: warning Draft
This version may still change before it is published.
:::

A pack is a folder of data. The engine reads three kinds of file from it:

```text
food/
├── pack.json          what the pack is, its shape, values, graphs and phases
├── rules.json         the rules
├── *.schema.json      the JSON Schema the shape names, if any
└── examples/          files that pass and fail, see Examples
```

Every path a pack names MUST stay inside its folder: no leading `/`, no `..` segment and no segment that starts with
`.`. A schema MUST NOT refer to anything outside itself, so that a pack is checked offline.

`pack.json` MUST meet [`pack.schema.json`](https://github.com/verifiableformats/verifier/blob/main/schema/pack.schema.json)
and `rules.json` MUST meet [`rules.schema.json`](https://github.com/verifiableformats/verifier/blob/main/schema/rules.schema.json).

## pack.json

```json
{
  "id": "vpf",
  "version": "1.1.0",
  "says": "A plan in VPF 1.1 has no problem that section 6 of its specification defines.",
  "shape": { "schema": "plan.schema.json", "code": "file.invalid", "says": "The file is not a plan in VPF 1.1." },
  "phases": ["plan", "references"],
  "values": [{ "name": "ids", "is": "root.steps.map(s, s.id)" }],
  "graphs": [{ "name": "waits", "nodes": "/steps/*", "edges": "index > 0 ? [index - 1] : []" }]
}
```

| Field     | Required | What it is                                                                                  |
| --------- | -------- | ------------------------------------------------------------------------------------------- |
| `id`      | yes      | The pack's name: small letters and digits, words joined by `-`. It never changes.           |
| `version` | yes      | The pack's version, in [Semantic Versioning](https://semver.org).                           |
| `says`    | yes      | What the pack checks, in one plain sentence.                                                |
| `source`  | no       | The `repository` and full `commit` the pack's knowledge was written from.                   |
| `shape`   | no       | The JSON Schema the whole file must meet before any rule runs.                              |
| `phases`  | no       | The names of the phases, in order. Defaults to `["rules"]`.                                 |
| `values`  | no       | Values computed once, in order, before any rule.                                            |
| `graphs`  | no       | Graphs over nodes of the file, computed after the values.                                   |

## Shape

`shape.schema` names a JSON Schema file of the pack. `shape.code` is the problem code of a file that is not JSON or
does not meet the schema; it defaults to the pack id followed by `.shape`. `shape.says` is that problem's sentence.

The engine reports one shape problem for each place the file breaks the schema, with that place as its location, and
does not run the pack's values, graphs or rules.

## Values

Each value has a `name` and an expression `is`. The engine computes the values in order, after the shape passes. An
expression reads `root`, the whole file, and every earlier value by name. Every rule reads every value.

Names are small letters, digits and `_`. A value or graph MUST NOT take a name another value or graph of the pack
takes, nor `root`, `self`, `index` or `path`.

## Graphs

A graph has a `name`, a pattern `nodes` that selects its nodes (see [Rules](./rules#targets)), an expression `edges`
and, optionally, an expression `key`. Both expressions read the node as `self` and its position among the nodes as
`index`, with `root` and every value.

- With `key`, `edges` gives a list of keys, and an edge goes to the first node whose key equals it.
- Without `key`, `edges` gives a list of positions.

An edge that names no node is left out. The graph becomes a value of its name: for each node, by position, the sorted
positions of every node it reaches through one edge or more. A node on a cycle reaches itself, so
`index in name[index]` holds exactly for the nodes on a cycle.

## Phases

Every rule belongs to a phase, the first one when it names none. The engine runs the phases in order and stops after
the first phase that finds a problem. A pack uses phases when a later check only makes sense on a file that passed the
earlier ones, as references only make sense once every id is valid.

## Pinning

The digest of a pack is the SHA-256 of the files the engine reads from it (`pack.json`, `rules.json` and the shape
schema), taken in the order of their paths, each as its path, a zero byte, its length as eight big-endian bytes and its
bytes. A report names every pack by id, version and digest.
