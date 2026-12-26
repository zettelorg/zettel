import { readFileSync } from "node:fs";

import { beforeAll, expect, it } from "vitest";

import { initSync, TitleIndex, TitleRow, Visit } from "../src/lib/title-index/wasm/zettel_find.js";

/** What `mise run build:find` wrote. The rules are tested in Rust; this is about the file. */
const compiled = new URL("../src/lib/title-index/wasm/zettel_find_bg.wasm", import.meta.url);

beforeAll(() => {
  initSync({ module: readFileSync(compiled) });
});

/** What a search finds, as plain values. */
const found = (index: TitleIndex, text: string) =>
  index.search(text).map(({ number, name, marks }) => ({ number, name, marks: [...marks] }));

it("finds titles with the WebAssembly file that the browser gets", () => {
  const index = new TitleIndex();
  index.replace([
    new TitleRow(0, "🎉 Café budget", [], 400),
    new TitleRow(1, "Annual leave", ["Vacation"], 3),
    new TitleRow(2, "The budget", [], 400),
  ]);
  expect(found(index, "budget cafe")).toEqual([
    { number: 0, name: undefined, marks: [3, 7, 8, 14] },
    { number: 2, name: undefined, marks: [4, 10] },
  ]);
  expect(found(index, "vacat")).toEqual([{ number: 1, name: 0, marks: [0, 8] }]);

  index.personal([new Visit(2, 9000, 1)], Uint32Array.of(1));
  expect(found(index, "budget").map(({ number }) => number)).toEqual([2, 0]);

  index.patch([new TitleRow(2, "Roadmap", [], 0)], Uint32Array.of(0));
  expect(found(index, "budget")).toEqual([]);
  expect(found(index, "raodmap").map(({ number }) => number)).toEqual([2]);
  index.free();
});
