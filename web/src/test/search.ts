import type { PageNode, SearchHit, SearchResponse, TextPart } from "../api/types";

/** What the tests of search share: answers of the server, written short. */

/** `"the [soup] of the day"` as parts, with what is in brackets as what was found. */
export function parts(text: string): TextPart[] {
  return text
    .split(/(\[[^\]]*\])/)
    .filter((piece) => piece !== "")
    .map((piece) =>
      piece.startsWith("[")
        ? { text: piece.slice(1, -1), emphasis: "matched" }
        : { text: piece, emphasis: "plain" },
    );
}

/** A page that was found, with its title unmarked and nothing else, unless `changes` say so. */
export function aHit(page: PageNode, changes: Partial<SearchHit> = {}): SearchHit {
  return {
    ...page,
    title_parts: parts(page.title),
    found_as: null,
    path: [{ step: "space", name: "Engineering" }],
    snippet: null,
    reason: { why: "as_typed" },
    certainty: "complete",
    coverage: "whole",
    found_in: ["title"],
    words: 40,
    url: `https://notes.example.org/w/family/p/${page.id.replaceAll("-", "")}`,
    ...changes,
  };
}

/** An answer of the server with no page, from an index that is ready. */
export const nothingFound: SearchResponse = {
  items: [],
  read_as: [],
  query: { ignored: [], excluded: [], not_found: [] },
  complete: { counted: "all", pages: 0 },
  index: { index: "ready" },
  meaning: "off",
  next: null,
};

/** The same with these pages. */
export function found(hits: SearchHit[], changes: Partial<SearchResponse> = {}): SearchResponse {
  return { ...nothingFound, items: hits, ...changes };
}
