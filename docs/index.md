---
title: What is the verifier?
---

# What is the verifier?

The verifier is one engine that checks a file against packs of rules, and says what does not hold, where and why.

It knows no area of work by itself. What a plan, a menu or an app must be lives in packs, written as data: a JSON
Schema, values computed from the file, and rules with a code, a strength and a plain sentence. The same file and the
same packs always give the same report, so a check can be the proof that work is done.

## Why it matters

Agents now write plans and build apps, and their mistakes look like good work. A check that gives the same answer
every time, and explains each problem, lets anyone trust the result without reading every line.

- **For people**: they approve what they want in plain words, and see each problem as a sentence they can act on. When
  a good practice does not fit their case, they set it aside on the record, with who, why and the day.
- **For agents**: every mistake comes back with a code that never changes, a place in the file and a sentence, so the
  agent fixes it and tries again until the file passes.
- **For areas of work**: what experts know becomes rules and examples in a pack. Laws and rules of the craft are never
  set aside; good practices may be, by the owner of the work. A mistake found in practice becomes a new rule.

## The verifier, VPF and VBF

[VPF](https://verifiableformats.org/vpf/) is the plan: the steps, who does them and what proves each is done.
[VBF](https://verifiableformats.org/vbf/) is what a step builds, such as an app. The verifier is how a step is proven:
a plan's step runs `verify check` on what it built, and the work goes back to the agent until the file passes the packs
of its area and the criteria the person approved.

## Next

- [Check a file](./guides/check-a-file)
- [The specification](./specification/v0/)
- [The source code](https://github.com/verifiableformats/verifier)
