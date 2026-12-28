import { readFileSync } from "node:fs";

import { expect, it } from "vitest";

import { SAID_PARTS } from "../src/editor/ui/shown/html/said";

// The page that a block shows its HTML in is the server's, and what stands around it is the editor's. What
// the two say to each other, and where the one finds the other, is written down on both sides.
const read = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");
const shell = read("../../crates/server/src/sandbox/shell.html");
const served = read("../../crates/server/src/sandbox/mod.rs");
const frame = read("../src/editor/ui/shown/html/frame.ts");
const probe = read("../src/editor/ui/shown/html/holding.ts");

it("lets the empty page say exactly what the page around it reads", () => {
  const said = [...shell.matchAll(/\btell\(\{ is: "(\w+)"(?:, (\w+))? \}\)/g)].map(
    ([, is, part]) => [is, [part, "is"].filter((name) => name !== undefined).toSorted()],
  );
  // Every time that it says something is one of those.
  expect(said).toHaveLength(shell.match(/\btell\(/g)?.length ?? 0);
  expect(Object.fromEntries(said)).toEqual(SAID_PARTS);
});

it("tells the empty page one thing after the source, and the empty page reads that", () => {
  expect(frame.match(/\.postMessage\(\{ (\w+): /g)).toEqual([
    ".postMessage({ isIn: ",
    ".postMessage({ isIn: ",
  ]);
  expect(shell).toContain("isIn = dataOf(order).isIn === true;");
});

it("asks for the pages at the addresses that the server has them at", () => {
  const address = (source: string, name: string) =>
    new RegExp(`const ${name}(?:: &str)? = "(/sandbox/[a-z]+)";`).exec(source)?.[1];
  expect(address(frame, "RUNS")).toBe("/sandbox/html");
  expect(address(served, "RUN")).toBe(address(frame, "RUNS"));
  expect(address(served, "STILL")).toBe(address(frame, "STILL"));
  expect(address(served, "PROBE")).toBe(address(probe, "ADDRESS"));
  expect(address(probe, "ADDRESS")).toBe("/sandbox/probe");
});
