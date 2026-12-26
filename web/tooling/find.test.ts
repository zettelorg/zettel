import { readFileSync } from "node:fs";

import { expect, it } from "vitest";

import { initSync, TitleIndex } from "../src/lib/title-index/wasm/zettel_find.js";

/** What `mise run build:find` wrote. The tests of the crates are in Rust; this is about the file. */
const compiled = new URL("../src/lib/title-index/wasm/zettel_find_bg.wasm", import.meta.url);

it("finds a title with the WebAssembly file that the browser gets", () => {
  initSync({ module: readFileSync(compiled) });
  const index = new TitleIndex();
  index.replace(Uint32Array.of(7, 3), ["Café budget", "Roadmap"]);
  expect([...index.search("budget cafe")]).toEqual([7]);
});
