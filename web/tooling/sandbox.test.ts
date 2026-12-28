import { readFileSync } from "node:fs";

import { expect, it } from "vitest";

import { SAID_PARTS } from "../src/editor/ui/shown/html/said";

// The page that a block shows its HTML in is the server's, and what stands around it is the editor's. What
// the two say to each other, and where the one finds the other, is written down on both sides.
const read = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");
const shell = read("../../crates/server/src/sandbox/shell.html");
const served = read("../../crates/server/src/sandbox/mod.rs");
const frame = read("../src/editor/ui/shown/html/frame.ts");

it("lets the empty page say exactly what the page around it reads", () => {
  const said = [...shell.matchAll(/\btell\(\{ is: "(\w+)"(?:, (\w+))? \}\)/g)].map(
    ([, is, part]) => [is, [part, "is"].filter((name) => name !== undefined).toSorted()],
  );
  // Every time that it says something is one of those.
  expect(said).toHaveLength(shell.match(/\btell\(/g)?.length ?? 0);
  expect(Object.fromEntries(said)).toEqual(SAID_PARTS);
});

it("tells the empty page one thing, the source, and the empty page reads that", () => {
  expect(frame.match(/\.postMessage\(.*/g)).toEqual(['.postMessage({ html: this.html }, "*");']);
  expect(shell.match(/event\.data\b.*/g)).toEqual(["event.data.html));"]);
});

it("asks for the page at the address that the server has it at, and for no other", () => {
  const address = (source: string) =>
    [...source.matchAll(/"(\/sandbox\/[a-z/]*)"/g)].map(([, found]) => found);
  expect(address(frame)).toEqual(["/sandbox/still"]);
  expect(address(served)).toEqual(["/sandbox/still"]);
});
