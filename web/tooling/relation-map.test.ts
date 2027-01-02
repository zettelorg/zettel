import { readFileSync } from "node:fs";

import { expect, it } from "vitest";

import { answer } from "../src/ui/shown/diagram/answer.ts";

/** What the import of Trilium makes of a relation map whose titles have every sign that means something. */
const source = readFileSync(
  new URL("../../crates/import/tests/import/relation-map.mmd", import.meta.url),
  "utf8",
);

it("a relation map that was imported is drawn, and its titles are only text in it", async () => {
  const drawn = await answer({ source, variables: {} });
  if (drawn.is !== "drawn") throw new Error(JSON.stringify(drawn));
  const words = drawn.raw.svg
    .replaceAll(/<style>[^]*?<\/style>/g, "")
    .replaceAll(/<[^>]*>/g, " ")
    .replaceAll("&quot;", '"')
    .replaceAll("&lt;", "<")
    .replaceAll("&gt;", ">")
    .replaceAll("&amp;", "&")
    .replaceAll(/\s+/g, "");
  expect(words).toContain('1."Plan"[a]%%{init:{}}%%<b>`x`</b>#quot;end');
  expect(words).toContain('part|of"it"');
  expect(words).toContain("style:a#b;");
});
