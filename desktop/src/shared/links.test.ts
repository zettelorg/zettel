import { expect, it } from "vitest";

import { ExternalLink, LONGEST_ADDRESS } from "./links.ts";

it.each([
  ["https://example.org/garden?x=1#top", "https://example.org/garden?x=1#top"],
  ["http://example.org", "http://example.org/"],
  ["HTTPS://Example.org/", "https://example.org/"],
  ["mailto:ana@example.org?subject=Garden", "mailto:ana@example.org?subject=Garden"],
])("takes %s for the system's browser", (raw, href) => {
  expect(ExternalLink.read(raw)?.href).toBe(href);
});

it.each([
  "file:///etc/passwd",
  "FILE:///etc/passwd",
  "javascript:alert(1)",
  "data:text/html,<p>x</p>",
  "blob:https://example.org/1",
  "ftp://example.org/",
  "smb://example.org/share",
  "ms-msdt:/id",
  "vscode://open",
  "zettel-app://picker/index.html",
  "about:blank",
  "//example.org/",
  "/w/family",
  "example.org",
  "",
])("refuses %j, which could start a program or open a file", (raw) => {
  expect(ExternalLink.read(raw)).toBeNull();
});

it("refuses an address with a name in front of its host, which pretends to be another", () => {
  expect(ExternalLink.read("https://example.org@example.com/")).toBeNull();
  expect(ExternalLink.read("https://ana:secret@example.org/")).toBeNull();
});

it("takes an address up to its longest length, and none beyond", () => {
  const start = "https://example.org/";
  expect(ExternalLink.read(start + "x".repeat(LONGEST_ADDRESS - start.length))).not.toBeNull();
  expect(ExternalLink.read(start + "x".repeat(LONGEST_ADDRESS - start.length + 1))).toBeNull();
});

it("measures the address that the system is given, which is longer than it was typed", () => {
  // One such letter is nine once it is encoded.
  const typed = `https://example.org/${"字".repeat(300)}`;
  expect(typed.length).toBeLessThan(LONGEST_ADDRESS);
  expect(ExternalLink.read(typed)).toBeNull();
  expect(
    ExternalLink.read(`https://example.org/${"字".repeat(200)}`)?.href.length,
  ).toBeLessThanOrEqual(LONGEST_ADDRESS);
});
