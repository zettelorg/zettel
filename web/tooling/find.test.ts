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
  index
    .search(text)
    .map(({ number, name, marks, guessed }) => ({ number, name, marks: [...marks], guessed }));

it("finds titles with the WebAssembly file that the browser gets", () => {
  const index = new TitleIndex();
  index.replace([
    new TitleRow(0, "🎉 Café budget", [], 400),
    new TitleRow(1, "Annual leave", ["Vacation"], 3),
    new TitleRow(2, "The budget", [], 400),
  ]);
  expect(found(index, "budget cafe")).toEqual([
    { number: 0, name: undefined, marks: [3, 7, 8, 14], guessed: false },
    { number: 2, name: undefined, marks: [4, 10], guessed: true },
  ]);
  expect(found(index, "vacat")).toEqual([{ number: 1, name: 0, marks: [0, 8], guessed: false }]);

  index.personal([new Visit(2, 9000, 1)], Uint32Array.of(1));
  expect(found(index, "budget").map(({ number }) => number)).toEqual([2, 0]);

  index.patch([new TitleRow(2, "Roadmap", [], 0)], Uint32Array.of(0));
  expect(found(index, "budget")).toEqual([]);
  expect(found(index, "raodmap").map(({ number }) => number)).toEqual([2]);
  index.free();
});

/** The lines of one kind that `expected_hits` in crates/search-eval/src/titles.rs writes. */
function expected(kind: "row" | "query"): string[][] {
  const file = new URL("../../crates/search-eval/tests/expected-hits.tsv", import.meta.url);
  const lines = readFileSync(file, "utf8").split("\n");
  return lines
    .map((line) => line.split("\t"))
    .flatMap(([is, ...rest]) => (is === kind ? [rest] : []));
}

it("finds the same as the Rust code, in the same order", () => {
  const index = new TitleIndex();
  const visits: Visit[] = [];
  const favourites: number[] = [];
  index.replace(
    expected("row").map(([number, age, favourite, score, since, title = ""]) => {
      if (score) visits.push(new Visit(Number(number), Number(score), Number(since)));
      if (favourite) favourites.push(Number(number));
      return new TitleRow(Number(number), title, [], Number(age));
    }),
  );
  index.personal(visits, favourites);

  const queries = expected("query");
  expect(queries.length).toBeGreaterThanOrEqual(66);
  for (const [text = "", hits] of queries) {
    const here = index.search(text).map(({ number, marks }) => `${number}:${marks.join(",")}`);
    expect(here.join(" "), text).toBe(hits);
  }
  index.free();
});
