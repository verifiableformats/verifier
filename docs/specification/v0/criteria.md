# Criteria

::: warning Draft
This version may still change before it is published.
:::

The criteria of a wish are the rules that come from one person's request for one work, such as "the menu has no more
than 30 items". An agent writes them from the wish, the person approves them in plain words, and from then on they do
not change while the work is built.

A criteria file is a [rules file](./rules) whose every rule has the strength `desire`. Packs hold no `desire` rule.

```json
[
  {
    "id": "wish.items.few",
    "strength": "desire",
    "target": "",
    "check": "size(menu_items) <= 30",
    "says": "The menu has more than 30 items.",
    "origin": "the owner's wish, approved 2026-12-08"
  }
]
```

Here `menu_items` is a value of the VBF `food` pack.

`verify check menu.vbf.json --pack ... --criteria criteria.json` runs the criteria beside the packs' rules:

- They run after the packs, the shape and the kinds pass, in one phase of their own, and report under the pack name
  `criteria`.
- They read the file, `kinds`, and every value and graph of every pack of the check. A name two packs share is left
  out, since a criterion could not tell which one it means.
- A criterion MAY target a kind (`food:MenuItem`) of any pack of the check.
- A criterion MUST NOT take a code of a pack of the check. A clash, or a kind no pack declares, is the problem
  `verifier.pack`.
- The person who approved a criterion MAY [waive](./waivers) it at one place.

The report gives the SHA-256 of the criteria file, so a change to approved criteria is seen.

`verify check criteria.json --as criteria` checks a criteria file on its own: it meets the rules schema, every rule is
a desire, and every check compiles. A plan uses it as the proof of the step that writes the criteria.

## In a VPF plan

The verifier enters a [VPF](https://verifiableplanformat.org) plan as a proof by command, with no change to VPF:

```json
{
  "$schema": "vpf/1.1",
  "wish": "A digital menu with table orders",
  "steps": [
    { "id": "criteria", "by": "agent", "do": "Turn the owner's wish into checkable rules in criteria.json.",
      "proof": [
        { "by": "algorithm", "run": "verify check criteria.json --as criteria" },
        { "by": "person", "ask": "Are these the rules your menu must meet?" } ] },
    { "id": "build", "by": "agent", "after": ["criteria"], "do": "Write menu.vbf.json from the paper menu.",
      "proof": [
        { "by": "algorithm", "run": "verify check menu.vbf.json --pack packs/core --packs packs --criteria criteria.json --waivers waivers.json --sarif reports/build.sarif" } ] }
  ]
}
```

When the work breaks a rule, the command ends with 1 and its words, each problem's code, place and sentence, go back
to the agent, which fixes the work and tries again.
