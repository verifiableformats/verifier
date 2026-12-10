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

A check runs in gates. Each gate runs only when every earlier gate found no problem.

1. **Packs.** The packs given, then every pack the file [uses](./packs#uses-and-depends) and every pack those depend
   on, found in a library of packs. A pack that is missing, or two versions of one pack, is the problem
   `verifier.pack`.
2. **Shape.** For every pack with a file schema, the file MUST be JSON and MUST meet it. Otherwise the check reports
   the pack's shape code.
3. **Kinds.** The packs' [locators](./packs#locators) find the nodes of each kind, and every node MUST meet its
   kind's schema, under the shape code of the kind's pack.
4. **Values and graphs.** Each pack computes its [values](./packs#values), in order, then its
   [graphs](./packs#graphs), after the packs it depends on.
5. **Phases.** Each pack runs the rules of its [phases](./packs#phases) in order. A phase runs only when the pack's
   earlier phases found no problem that is not waived. The [criteria](./criteria) of a wish, when given, run beside
   them.

Last, the check applies the person's [waivers](./waivers). A file passes when every problem the check finds, if any, is
waived.

## Parts of this specification

| Part                         | What it says                                                   |
| ---------------------------- | -------------------------------------------------------------- |
| [Packs](./packs)             | The folder of a pack and its `pack.json`.                      |
| [Rules](./rules)             | The rules file, targets and what a check may read.             |
| [Functions](./functions)     | The functions the verifier adds to CEL.                        |
| [Criteria](./criteria)       | The rules of one wish, and the verifier in a VPF plan.         |
| [Waivers](./waivers)         | A person's record that a rule does not hold at one place.      |
| [Examples](./examples)       | How a pack proves itself with files that pass and fail.        |
| [Catalog and fetch](./fetch) | Where packs are published, and how a folder of them is locked. |
| [Report](./report)           | Problems, codes, the SARIF profile and plain words.            |

## Terms

- **File**: what is checked, a JSON document.
- **Pack**: a folder with the knowledge of a domain as data.
- **Kind**: a sort of node a pack knows, such as a dish of a menu, written `pack:Kind`.
- **Library**: the packs a check may take the packs it needs from.
- **Catalog**: the list of published packs, each version with its archive, digest and provenance.
- **Criteria**: the rules of one wish, all of strength `desire`, approved by the person.
- **Waiver**: a person's record that a `practice` or `desire` rule does not hold at one place.
- **Rule**: a check with an id, a strength, a target and a sentence.
- **Problem**: a place where a rule does not hold, reported with the rule's id as its code.
