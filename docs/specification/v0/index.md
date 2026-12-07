# Overview

::: warning Draft
This version may still change before it is published.
:::

The key words "MUST", "MUST NOT", "SHOULD", "SHOULD NOT" and "MAY" are to be read as described in
[RFC 2119](https://www.rfc-editor.org/rfc/rfc2119) and [RFC 8174](https://www.rfc-editor.org/rfc/rfc8174) when, and
only when, they appear in capitals.

The verifier is one engine that checks any file against packs of rules and reports, rule by rule, what does not
hold. The engine knows no domain. What a menu, a plan or a circuit must be lives in packs, as data: a JSON Schema,
values and graphs computed from the file, and rules written in the
[Common Expression Language](https://cel.dev) (CEL).

## The three promises

1. **Deterministic.** The same file and the same packs give the same report, byte for byte. No rule reads a clock, a
   network or anything random, and every evaluation runs within a fixed count of iterations.
2. **Domain-free.** The engine reads packs and nothing else. A new domain is a new pack, never a change to the engine.
3. **Read-only.** The engine never changes a file, a pack or a rule. It reads and reports.

## How a check runs

For each pack, in the order given:

1. **Shape.** When the pack has a shape, the file MUST be JSON and MUST meet the pack's JSON Schema. Otherwise the
   check reports the pack's shape code and goes no further with that pack.
2. **Values and graphs.** The engine computes the pack's [values](./packs#values), in order, then its
   [graphs](./packs#graphs).
3. **Phases.** The engine runs the rules of each [phase](./packs#phases) in order. A phase runs only when the shape
   and every earlier phase found no problem.

A file passes when no pack finds a problem.

## Parts of this specification

| Part                          | What it says                                               |
| ----------------------------- | ---------------------------------------------------------- |
| [Packs](./packs)              | The folder of a pack and its `pack.json`.                  |
| [Rules](./rules)              | The rules file, targets and what a check may read.         |
| [Functions](./functions)      | The functions the verifier adds to CEL.                    |
| [Examples](./examples)        | How a pack proves itself with files that pass and fail.    |
| [Report](./report)            | Problems, codes, the SARIF profile and plain words.        |

## Terms

- **File**: what is checked, a JSON document.
- **Pack**: a folder with the knowledge of a domain as data.
- **Rule**: a check with an id, a strength, a target and a sentence.
- **Problem**: a place where a rule does not hold, reported with the rule's id as its code.
