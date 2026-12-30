import { describe, expect, it } from "vitest";

import { testId } from "@/test/ids";

import { sayPlace, sayRestore, type PagePlace, type RestoreTo } from "./place";

const page = testId("PageId", 1);
const other = testId("PageId", 2);
const space = testId("SpaceId", 3);

const inPage = { in: "page", page_id: page } as const;
const inSpace = { in: "space", space_id: space } as const;

describe("a place in the words of a request", () => {
  it.each<[PagePlace, object]>([
    [
      { parent: inPage, order: { to: "first" } },
      { parent_page_id: page, position: "first" },
    ],
    [
      { parent: inSpace, order: { to: "last" } },
      { space_id: space, position: "last" },
    ],
    // The other page can be somewhere else by then, so what it is in is said too.
    [
      { parent: inPage, order: { to: "before", page_id: other } },
      { parent_page_id: page, before_page_id: other },
    ],
    [
      { parent: inSpace, order: { to: "after", page_id: other } },
      { space_id: space, after_page_id: other },
    ],
  ])("%j", (place, said) => {
    expect(sayPlace(place)).toEqual(said);
  });
});

describe("the way out of the trash in the words of a request", () => {
  it.each<[RestoreTo, object]>([
    [{ to: "original" }, { access_change: "ask" }],
    [
      { to: "into", parent: inPage, access_change: "accept" },
      { parent_page_id: page, position: "last", access_change: "accept" },
    ],
  ])("%j", (to, said) => {
    expect(sayRestore(to)).toEqual(said);
  });
});
