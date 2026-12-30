import { describe, expect, it } from "vitest";

import { testId } from "@/test/ids";

import {
  parentRefOf,
  placeIn,
  sayPlace,
  sayRestore,
  type PagePlace,
  type RestoreTo,
} from "./place";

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

describe("a place in the words of an answer", () => {
  it("leads back to what the page is in, and says the space of a page that is in another one", () => {
    const above = { in_space_id: space };
    expect(parentRefOf(placeIn(inPage, above))).toEqual(inPage);
    expect(parentRefOf(placeIn(inSpace, undefined))).toEqual(inSpace);
    expect(placeIn(inPage, above)).toMatchObject({ space_id: null, in_space_id: space });
    expect(placeIn(inSpace, undefined)).toMatchObject({ space_id: space, in_space_id: space });
  });

  it.each([true, false])("names nothing that its reader cannot open, detached: %s", (detached) => {
    const hidden = { parent_page_id: null, space_id: null, in_space_id: null, detached };
    expect(parentRefOf(hidden)).toBeNull();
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
