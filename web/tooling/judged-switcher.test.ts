import { readFileSync } from "node:fs";

import { expect, it } from "vitest";

import { lists, setUp, textSource } from "@/features/switcher/model-testing";
import { aNode } from "@/test/pages";
import { aHit } from "@/test/search";

/** The queries that `cargo test -p zettel-search-eval` judges, and what the switcher shows of what is found for them. */
const sheet = new URL("../../crates/search-eval/tests/switcher.tsv", import.meta.url);

const lines = readFileSync(sheet, "utf8")
  .split("\n")
  .filter((line) => line !== "" && !line.startsWith("#"))
  .map((line) => line.split("\t"));

const words = (field = "") => field.split(" ").filter((word) => word !== "");
const isGuess = (hit: string) => hit.endsWith("?");
const nameOf = (hit: string) => hit.replace("?", "");

/** What the switcher lists once this browser and the server have answered. */
function shownFor(text: string, titles: readonly string[], server: readonly string[]): string[] {
  const names = [...new Set([...titles, ...server].map(nameOf))];
  const pages = new Map(names.map((name, at) => [name, aNode(at + 1, { title: name })]));
  const nodes = (hits: readonly string[]) => hits.flatMap((hit) => pages.get(nameOf(hit)) ?? []);
  const texts = textSource();
  const { model, guess } = setUp(lists({ actions: [] }, [...pages.values()]), texts.source);
  model.type(text);
  guess(text, nodes(titles.filter((hit) => !isGuess(hit))), nodes(titles.filter(isGuess)));
  texts.found(
    server.flatMap((hit) =>
      nodes([hit]).map((page) => aHit(page, { certainty: isGuess(hit) ? "guessed" : "complete" })),
    ),
  );
  const ids = new Map([...pages].map(([name, { id }]) => [id as string, name]));
  return model.view().rows.flatMap(({ key }) => ids.get(key) ?? []);
}

it("lists what the quality gate judges", () => {
  expect(lines.length).toBeGreaterThan(100);
  for (const [text = "", titles, server, shown] of lines) {
    expect(shownFor(text, words(titles), words(server)), text).toEqual(words(shown));
  }
});
