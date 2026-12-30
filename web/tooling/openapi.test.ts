import { readFileSync } from "node:fs";

import { expect, it } from "vitest";

import { errorStatuses } from "../src/test/error-statuses";

const openapi = readFileSync(new URL("../../api/openapi.json", import.meta.url), "utf8");

/** The `pattern` of a text of one line, which may be empty: `single-line.test.ts` reads that one. */
const lines = /^\^\[\^[^\]]*\]\*\$$/;

/** Each `pattern` in the document, read as a JSON Schema validator does: as a Unicode RegExp. */
const all = [...openapi.matchAll(/"pattern": ("(?:[^"\\]|\\.)*")/g)]
  .map(([, quoted]): unknown => JSON.parse(quoted ?? ""))
  .map((pattern) => new RegExp(String(pattern), "u"));
/** A version of a page is written in hex digits. All others are for names, or for a line. */
const isOfBytes = ({ source }: RegExp) => source.startsWith("^[0-9a-f]{");
const patterns = all.filter((pattern) => !isOfBytes(pattern) && !lines.test(pattern.source));

it("documents versions of a page, places in results and what the desktop app makes as a fixed number of hex digits", () => {
  const versions = all.filter(isOfBytes);
  expect(versions.map(({ source }) => source).toSorted()).toEqual([
    "^[0-9a-f]{48}$",
    // A sign-in to the desktop app has two of these: its challenge and its state.
    "^[0-9a-f]{64}$",
    "^[0-9a-f]{64}$",
    "^[0-9a-f]{64}$",
    "^[0-9a-f]{66}$",
  ]);
});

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
