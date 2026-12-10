# Packs

::: warning Draft
This version may still change before it is published.
:::

A pack is a folder of data. The engine reads three kinds of file from it:

```text
food/
├── pack.json          what the pack is, what it depends on, its shape, kinds, values, graphs and phases
├── rules.json         the rules
├── *.schema.json      the JSON Schemas of the shape and of the kinds, if any
└── examples/          files that pass and fail, see Examples
```

Every path a pack names MUST stay inside its folder: no leading `/`, no `..` segment and no segment that starts with
`.`. A schema MUST NOT refer to anything outside itself, so that a pack is checked offline.

`pack.json` MUST meet [`verifier-pack-0.schema.json`](https://verifiableformats.org/schema/verifier-pack-0.schema.json)
and `rules.json` MUST meet [`verifier-rules-0.schema.json`](https://verifiableformats.org/schema/verifier-rules-0.schema.json).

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
| `id`      | yes      | The pack's name, see [Ids](#ids). It never changes.                                         |
| `version` | yes      | The pack's version, in [Semantic Versioning](https://semver.org).                           |
| `says`    | yes      | What the pack checks, in one plain sentence.                                                |
| `layer`   | no       | Where the pack stands: `core`, `interface`, `domain` or `country`. See [Layers](#layers).   |
| `source`  | no       | The `repository` and full `commit` the pack's knowledge was written from.                   |
| `depends` | no       | The packs this pack builds on, each id with its exact version.                              |
| `uses`    | no       | Where the file names the packs it uses.                                                     |
| `shape`   | no       | The JSON Schema the whole file must meet, and the problem code of shape.                    |
| `kinds`   | no       | The kinds of nodes the pack knows, each with its JSON Schema.                               |
| `locate`  | no       | How to find the nodes of each kind.                                                         |
| `phases`  | no       | The names of the phases, in order. Defaults to `["rules"]`.                                 |
| `values`  | no       | Values computed once, in order, before any rule.                                            |
| `graphs`  | no       | Graphs over nodes of the file, computed after the values.                                   |

## Ids

An id is small letters and digits, words joined by `-`, starting with a letter: `food`, `country-br`. That is the id of
an official pack.

A community pack's id is its publisher's name, a dot and such a word: `maria.sushi`. The publisher's name is small
letters and digits, words joined by `-`, as a GitHub account's name in small letters. Its kinds are written with the
whole id, `maria.sushi:Roll`, and every one of its problem codes, the shape code included, MUST start with its id and a
dot, such as `maria.sushi.roll.rice`, so that two publishers never share a code.

The ids `verifier` and `criteria` are kept for the engine: no pack takes them.

## Layers

A pack MAY say its layer, from the lowest: `core` (what every file of a format is made of), `interface` (how people
see and use what is built), `domain` (one area of work, such as food) and `country` (the laws and customs of one
country). A pack depends only on packs of its own layer or a lower one: when both say their layer, a pack that depends
on a pack of a higher layer is the problem `verifier.pack`.

## Shape

`shape.schema` names a JSON Schema file of the pack. `shape.code` is the problem code of a file that is not JSON or
does not meet the schema, and of a node that does not meet its kind's schema; it defaults to the pack id followed by
`.shape`. `shape.says` is that problem's sentence. A pack with kinds and no file schema MAY give `shape` with only a
code.

The engine reports one shape problem for each place the file breaks a schema, with that place as its location, and
runs no value, graph or rule of any pack.

## Uses and depends

A format pack, such as the pack of a build format, says where a file names the packs it uses:
`"uses": { "at": "/uses" }`. The field there is a list of `id@version`, such as `["food@0.1.0"]`. A pack names the
packs it builds on in `depends`, each id with its exact version: `"depends": { "core": "0.1.0" }`.

A check starts with the packs given and adds, pack after pack, every pack they use or depend on, taking each from its
library by id and exact version. One check uses one version of each pack. The engine reports `verifier.pack`, and goes
no further, when:

- the library does not hold a pack at the version asked, or an entry of `uses` is not `id@version`;
- two packs of the check ask for two versions of one pack;
- two packs of the check have the same problem code;
- a pack names a value or graph as a pack it depends on does, or two packs it depends on share a name;
- a pack names a kind that the pack it depends on does not declare;
- a pack depends on a pack of a higher [layer](#layers);
- packs depend on each other in a loop.

## Kinds

`kinds` maps each kind's name, which starts with a capital letter, to a JSON Schema file of the pack:
`"kinds": { "Dish": "kinds/Dish.schema.json" }`. Everything else names the kind with its pack id: `food:Dish`.

## Locators

A locator finds the nodes of a kind. `at` is a pattern (see [Rules](./rules#targets)) and `kind` an expression that
reads the node as `self`, with `root`, `index`, `path` and `kinds`, and gives the node's kind as `pack:Kind`, or null or the
empty text for none:

```json
"locate": [
  { "at": "/parts/*", "kind": "has(self.kind) ? self.kind : null" },
  { "in": "food:Dish", "at": "/options/*", "kind": "'food:Option'" }
]
```

A locator without `in` looks in the whole file. A locator with `in` looks inside every node located as that kind, so
kinds can sit inside kinds; its `path` follows on from the outer node's, and `index` is the position in the last list
matched. The engine runs the locators of every pack in the check until no new node is found. A node is located once per
kind.

A locator names in `in` only kinds of its own pack or of the packs it depends on. A node whose kind no pack of the check
declares is the problem `verifier.kind`. A format pack SHOULD locate the top-level kinds of a file; a pack of a domain
locates the kinds inside its own.

## Values

Each value has a `name` and an expression `is`. The engine computes the values in order, after the kinds pass. An
expression reads `root`, the whole file, `kinds`, every kind of the packs of the check, every earlier value by name, and the values and graphs of the packs the pack
depends on. Every rule of the pack reads every one of those.

Names are small letters, digits and `_`. A value or graph MUST NOT take a name another value or graph of the pack
takes, nor `root`, `self`, `index`, `path` or `kinds`.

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

Every rule belongs to a phase, the first one when it names none. The engine runs a pack's phases in order and stops
that pack after its first phase that finds a problem. A pack uses phases when a later check only makes sense on a file that passed the
earlier ones, as references only make sense once every id is valid.

## Pinning

The digest of a pack is the SHA-256 of the files the engine reads from it (`pack.json`, `rules.json`, the shape
schema and the kind schemas), taken in the order of their paths, each as its path, a zero byte, its length as eight big-endian bytes and its
bytes. A report names every pack by id, version and digest.
