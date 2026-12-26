import { readFileSync } from "node:fs";

import { expect, it } from "vitest";

import { errorStatuses } from "../src/test/error-statuses";

const openapi = readFileSync(new URL("../../api/openapi.json", import.meta.url), "utf8");

/** The `pattern` of a text of one line, which may be empty: `single-line.test.ts` reads that one. */
const lines = /^\^\[\^[^\]]*\]\*\$$/;

/**
 * Each `pattern` of a name in the document, read as a JSON Schema validator does: as a Unicode
 * RegExp.
 */
const patterns = [...openapi.matchAll(/"pattern": ("(?:[^"\\]|\\.)*")/g)]
  .map(([, quoted]): unknown => JSON.parse(quoted ?? ""))
  .filter((pattern) => !lines.test(String(pattern)))
  .map((pattern) => new RegExp(String(pattern), "u"));

it("documents names with patterns that JavaScript reads as the server means them", () => {
  expect(patterns.length).toBeGreaterThan(0);
  for (const pattern of patterns) {
    for (const good of ["a", " a b ", "\u{1f469}\u200d\u{1f4bb}"]) expect(good).toMatch(pattern);
    for (const bad of ["", " ", "\u200b", "a\0", "a\u202eb", "a\u2028b"]) {
      expect(bad).not.toMatch(pattern);
    }
  }
});

it("documents each error code with the status that the mocked server uses", () => {
  const documented: unknown[] = [];
  JSON.parse(openapi, (key, value: unknown) => {
    if (key === "x-status") documented.push(value);
    return value;
  });
  expect(documented).toEqual([errorStatuses]);
});
