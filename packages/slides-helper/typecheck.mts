import type { CslItem, Diagnostic, Inline, Request, Response } from "./protocol.mjs";

const item: CslItem = { id: "book", title: "Book", issued: { "date-parts": [[2026]] } };
const input: Request = {
  schemaVersion: 3,
  eqnums: "none",
  extensions: ["mathtools"],
  scopes: {
    body: { equations: [{ key: "m", tex: "x", display: false }], citations: [] },
    notes: { equations: [], citations: [] },
  },
  csl: { items: [item], style: "style", locale: "locale" },
};
const text: Inline = { kind: "text", text: "Title" };
const label: Inline = { kind: "link", href: "#book", children: [{ kind: "emphasis", children: [text] }] };
const issue: Diagnostic = { scope: null, key: null, severity: "error", code: "invalid", message: "Invalid" };
const failed: Response = { schemaVersion: input.schemaVersion, status: "failed", diagnostics: [issue] };

const output = { equations: [], citations: [{ key: "ref", inlines: [label] }], bibliography: [] };
const success: Response = {
  schemaVersion: input.schemaVersion,
  status: "ok",
  scopes: { body: output, notes: output },
  notices: { math: null, citations: { attribution: "CSL", license: "license" } },
  diagnostics: [],
};

// @ts-expect-error A bibliography item needs a string ID.
const missing: CslItem = { title: "Book" };
// @ts-expect-error A link must have an href.
const link: Inline = { kind: "link", children: [label] };
// @ts-expect-error A diagnostic's scope and key are required, even when null.
const incomplete: Diagnostic = { severity: "error", code: "missing", message: "Missing" };
// @ts-expect-error The version must match the helper protocol.
const obsolete: Request = { ...input, schemaVersion: 2 };
void [success, failed, missing, link, incomplete, obsolete];
