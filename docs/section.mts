// How the verifier appears on verifiableformats.org, under /verifier/. Every link is relative to this folder: "" is
// its first page.

export default {
  name: "verifier",
  title: "Verifier",
  short: "Verifier",
  description:
    "The verifier is one deterministic engine that checks any file against packs of rules, and says what does not hold, where and why.",
  repository: "verifiableformats/verifier",
  schemas: [
    "schema/verifier-catalog-0.schema.json",
    "schema/verifier-lock-0.schema.json",
    "schema/verifier-pack-0.schema.json",
    "schema/verifier-rules-0.schema.json",
    "schema/verifier-waivers-0.schema.json",
  ],
  nav: [
    { text: "Documentation", link: "", match: "($|guides/)" },
    { text: "Specification", link: "specification/v0/" },
  ],
  sidebar: {
    "": [
      {
        text: "Get started",
        items: [
          { text: "What is the verifier?", link: "" },
          { text: "Check a file", link: "guides/check-a-file" },
        ],
      },
    ],
    "specification/": [
      {
        text: "Version 0 (draft)",
        items: [
          { text: "Overview", link: "specification/v0/" },
          { text: "Packs", link: "specification/v0/packs" },
          { text: "Rules", link: "specification/v0/rules" },
          { text: "Functions", link: "specification/v0/functions" },
          { text: "Criteria", link: "specification/v0/criteria" },
          { text: "Waivers", link: "specification/v0/waivers" },
          { text: "Examples", link: "specification/v0/examples" },
          { text: "Catalog and fetch", link: "specification/v0/fetch" },
          { text: "Report", link: "specification/v0/report" },
        ],
      },
    ],
  },
};
