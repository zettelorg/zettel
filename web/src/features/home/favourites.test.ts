import { describe, expect, it } from "vitest";

import type { Favorite, PageOrder } from "@/api/types";
import { testId } from "@/test/ids";
import { testPosition } from "@/test/pages";

import { moved, orderAt, putBack, without } from "./favourites";
import { edgeAt } from "./use-reorder";

const page = (n: number) => testId("PageId", n);
const favourite = (n: number): Favorite => ({ page_id: page(n), position: testPosition(`a${n}`) });
const list = [favourite(1), favourite(2), favourite(3), favourite(4)];
const ids = (favourites: readonly Favorite[]) =>
  favourites.map(({ page_id }) => Number.parseInt(page_id.slice(-2), 16));

describe("the favourites as they are shown before the server answers", () => {
  it.each<[string, number, PageOrder, number[]]>([
    ["first", 3, { to: "first" }, [3, 1, 2, 4]],
    ["last", 2, { to: "last" }, [1, 3, 4, 2]],
    ["before another", 4, { to: "before", page_id: page(2) }, [1, 4, 2, 3]],
    ["after another", 1, { to: "after", page_id: page(3) }, [2, 3, 1, 4]],
    ["where it is", 2, { to: "after", page_id: page(1) }, [1, 2, 3, 4]],
    ["nowhere, next to one that is not there", 2, { to: "before", page_id: page(9) }, [1, 2, 3, 4]],
    ["nowhere, next to itself", 2, { to: "before", page_id: page(2) }, [1, 2, 3, 4]],
  ])("moves one %s", (_, which, order, expected) => {
    expect(ids(moved(list, page(which), order))).toEqual(expected);
  });

  it("leaves the list alone when the page is no favourite", () => {
    expect(moved(list, page(9), { to: "first" })).toBe(list);
  });

  it("takes one out", () => {
    expect(ids(without(list, page(2)))).toEqual([1, 3, 4]);
  });
});

describe("a change that the server refused", () => {
  it("puts a favourite back where it was", () => {
    const after = moved(list, page(4), { to: "first" });
    expect(ids(putBack(after, page(4), list[3], 3))).toEqual([1, 2, 3, 4]);
    expect(ids(putBack(without(list, page(2)), page(2), list[1], 1))).toEqual([1, 2, 3, 4]);
  });

  it("puts it at the end of a list that got shorter meanwhile", () => {
    expect(ids(putBack([favourite(1)], page(4), list[3], 3))).toEqual([1, 4]);
  });

  it("leaves the list alone when the page was no favourite before", () => {
    expect(putBack(list, page(9), undefined, -1)).toBe(list);
  });
});

describe("where a favourite goes when it is moved by one place or dropped", () => {
  it.each<[string, number, number, PageOrder | null]>([
    ["up", 3, 1, { to: "before", page_id: page(2) }],
    ["down", 2, 2, { to: "before", page_id: page(4) }],
    ["to the top", 3, 0, { to: "first" }],
    ["to the end", 1, 3, { to: "last" }],
    ["past the top", 1, -1, null],
    ["past the end", 4, 4, null],
    ["to its own place", 2, 1, null],
  ])("says how to move one %s", (_, which, to, expected) => {
    expect(orderAt(list, page(which), to)).toEqual(expected);
  });
});

describe("where a dragged favourite would land on a row", () => {
  it.each<[number, string]>([
    [100, "before"],
    [114, "before"],
    [115, "after"],
    [129, "after"],
  ])("with the pointer at %i of a row from 100 to 130: %s it", (y, edge) => {
    expect(edgeAt(100, 30, y)).toBe(edge);
  });
});
