import { readFileSync } from "node:fs";

import { expect, it } from "vitest";

import { FORBIDDEN, onOneLine, PAGE_TITLE_MAX } from "../src/api/single-line";

const openapi: unknown = JSON.parse(
  readFileSync(new URL("../../api/openapi.json", import.meta.url), "utf8"),
);

interface TextSchema {
  format?: unknown;
  pattern?: unknown;
  maxLength?: unknown;
}

/** The types of the document that are text of one line, by name. */
function singleLines(): Map<string, TextSchema> {
  const found = new Map<string, TextSchema>();
  JSON.stringify(openapi, (key, value: unknown) => {
    if (typeof value === "object" && value !== null && "format" in value) {
      const schema: TextSchema = value;
      if (schema.format === "single-line") found.set(key, schema);
    }
    return value;
  });
  return found;
}

it("the document says for every text of one line which characters it may hold", () => {
  const lines = singleLines();
  expect([...lines.keys()].sort()).toEqual([
    "CommentQuote",
    "InviteLabel",
    "PageTitle",
    "PreviewDescription",
    "PreviewTitle",
    "ProviderGroup",
    "PublicLinkNameInput",
    "SaidPerson",
    "SearchText",
    "VersionNameInput",
  ]);
  // One rule for all of them, and it is the one the browser holds a copy of.
  for (const schema of lines.values()) expect(schema.pattern).toBe(`^[^${FORBIDDEN}]*$`);
});

it("the browser takes out of a title exactly what the document's pattern refuses, for every character", () => {
  const pattern = new RegExp(String(singleLines().get("PageTitle")?.pattern), "u");
  const wrong: string[] = [];
  for (let code = 0; code <= 0x10ffff; code += 1) {
    // Half a pair is no character. A string can hold one, and JSON cannot send it.
    if (code >= 0xd800 && code <= 0xdfff) continue;
    const character = String.fromCodePoint(code);
    const kept = onOneLine(character) === character;
    if (kept !== pattern.test(character)) wrong.push(code.toString(16));
  }
  expect(wrong).toEqual([]);
});

it("the browser puts nothing into a title that the document refuses", () => {
  const pattern = new RegExp(String(singleLines().get("PageTitle")?.pattern), "u");
  const everythingForbidden = Array.from({ length: 0x2100 }, (_, code) =>
    String.fromCodePoint(code),
  ).join("x");
  expect(onOneLine(everythingForbidden)).toMatch(pattern);
});

it("the browser cuts a title where the document says a title ends", () => {
  expect(singleLines().get("PageTitle")?.maxLength).toBe(PAGE_TITLE_MAX);
});
