import { describe, expect, it } from "vitest";

import { testId } from "@/test/ids";

import { aRow } from "@/test/databases/things";
import { ALL, type Rows } from "./model";
import { togetherAt } from "./place";
import { type Fixed, isLonger, placeAmong, shownSets, type ShownSet } from "./shown";

const id = (n: number) => testId("PageId", 100 + n);
const ids = (...numbers: number[]) => numbers.map(id);

function rowsOf(order: readonly number[], missing = 0): Rows {
  const byId = new Map(order.map((n) => [id(n), aRow(n)]));
  const rest = missing === 0 ? ({ is: "all" } as const) : ({ is: "more", after: null } as const);
  const count = order.length + missing;
  return { sets: [{ key: ALL, group: null, count, order: ids(...order), rest }], byId, count };
}

const fixed = (n: number, more: Partial<Fixed> = {}): Fixed => ({
  id: id(n),
  page: id(n),
  set: ALL,
  goneFrom: [],
  spot: "start",
  row: aRow(n),
  ...more,
});

const only = (sets: readonly ShownSet[]) => sets[0]?.ids ?? [];
const first = (order: readonly number[]) => shownSets(rowsOf(order), [], []);

describe("the row that somebody is in", () => {
  it("stays between its neighbours when its own values send it elsewhere", () => {
    const was = first([1, 2, 3, 4, 5]);
    expect(only(shownSets(rowsOf([1, 3, 4, 5, 2]), [fixed(2)], was))).toEqual(ids(1, 2, 3, 4, 5));
  });

  it("stays there as well when it does not fit the filter any more", () => {
    const was = first([1, 2, 3]);
    expect(only(shownSets(rowsOf([1, 3]), [fixed(2)], was))).toEqual(ids(1, 2, 3));
  });

  it("does not go along with a neighbour that goes", () => {
    const was = first([1, 2, 3, 4, 5]);
    // Row 2, right above it, is the last one now.
    expect(only(shownSets(rowsOf([1, 3, 4, 5, 2]), [fixed(3)], was))).toEqual(ids(1, 3, 4, 5, 2));
  });

  it("is there once, whatever moves around it", () => {
    let seed = 5;
    const next = (most: number) => (seed = (seed * 1_103_515_245 + 12_345) % 2_147_483_648) % most;
    for (let turn = 0; turn < 300; turn += 1) {
      const order = Array.from({ length: 8 }, (_, at) => at + 1);
      const was = first(order);
      const held = 1 + next(8);
      const [moved] = order.splice(next(8), 1);
      if (moved !== undefined && next(3) > 0) order.splice(next(8), 0, moved);
      const shown = only(shownSets(rowsOf(order), [fixed(held)], was));
      expect(new Set(shown).size).toBe(shown.length);
      expect([...shown].sort()).toEqual([...new Set([...ids(...order), id(held)])].sort());
      // One other row has moved, so at most one is on another side of it than before.
      const before = new Set(only(was).slice(0, held - 1));
      const above = shown.slice(0, shown.indexOf(id(held)));
      const crossed = above.filter((one) => !before.has(one)).length;
      const left = [...before].filter((one) => shown.includes(one) && !above.includes(one)).length;
      expect(crossed + left).toBeLessThanOrEqual(1);
    }
  });
});

describe("a row that is being made", () => {
  it("stands at the end, also below rows that have not been read", () => {
    const made = fixed(9, { page: null, spot: "end" });
    expect(only(shownSets(rowsOf([1, 2]), [made], []))).toEqual(ids(1, 2, 9));
    const [long] = shownSets(rowsOf([1, 2], 50), [made], []);
    expect(long).toMatchObject({ ids: ids(1, 2), missing: 50, tail: ids(9) });
  });

  it("is not there a second time once its page is", () => {
    const made = fixed(9, { page: id(3), spot: "end" });
    expect(only(shownSets(rowsOf([1, 2, 3]), [made], []))).toEqual(ids(1, 2, 9));
  });
});

describe("a card that was dragged", () => {
  it("is in its new column alone, before the server has said so", () => {
    const { byId } = rowsOf([1, 2, 3]);
    const all = { is: "all" } as const;
    const rows: Rows = {
      byId,
      count: 3,
      sets: [
        { key: "a", group: null, count: 2, order: ids(1, 2), rest: all },
        { key: "b", group: null, count: 1, order: ids(3), rest: all },
      ],
    };
    const card = fixed(1, { set: "b", goneFrom: ["a"], spot: { after: id(3) } });
    expect(shownSets(rows, [card], []).map(({ ids: shown }) => shown)).toEqual([ids(2), ids(3, 1)]);
  });
});

it("a place is the one with the most old neighbours on their side", () => {
  expect(placeAmong(ids(1, 2, 4), ids(1, 2, 3, 4), id(3))).toBe(2);
  expect(placeAmong([], ids(1), id(1))).toBe(0);
});

it("a list got longer when more of it was read, and not when something in it has moved", () => {
  const lists = (order: readonly number[], missing: number) =>
    shownSets(rowsOf(order, missing), [], []);
  const was = lists([1, 2], 3);
  expect(isLonger(was, lists([1, 2, 3], 2))).toBe(true);
  expect(isLonger(was, lists([2, 1, 3], 2))).toBe(false);
  expect(isLonger(was, lists([1, 3], 2))).toBe(false);
  expect(isLonger(was, lists([1, 2, 3], 3))).toBe(false);
});

describe("rows that are put at the end of a list of which only a part is read", () => {
  const both = [fixed(1, { spot: "end" }), fixed(2, { spot: { after: id(1) } })];

  it("stand below what is not read, one behind the other, and there once it is", () => {
    const [long] = shownSets(rowsOf([1, 2, 3, 4], 50), both, first([1, 2, 3, 4]), id(2));
    expect(long).toMatchObject({ ids: ids(3, 4), missing: 50, tail: ids(1, 2) });
    const whole = shownSets(rowsOf([1, 2, 3, 4, 5]), both, long === undefined ? [] : [long]);
    expect(only(whole)).toEqual(ids(3, 4, 5, 1, 2));
  });

  it("are the last rows, and no number is said of them", () => {
    const lists = shownSets(rowsOf([1, 2, 3, 4], 50), [], []);
    expect(togetherAt(lists, ALL, ids(1, 2), "end")).toEqual({ isMoved: true, above: null });
    // The last ones that are read are not the last ones.
    expect(togetherAt(lists, ALL, ids(3, 4), "end")).toEqual({ isMoved: true, above: null });
    expect(togetherAt(first([1, 2, 3, 4]), ALL, ids(3, 4), "end").isMoved).toBe(false);
    expect(togetherAt(lists, ALL, ids(1, 2), { after: id(3) })).toEqual({
      isMoved: true,
      above: 1,
    });
    expect(togetherAt(lists, ALL, ids(1, 2), "start").isMoved).toBe(false);
  });
});

it("a row that was put behind one that is gone by now stands where the server has it", () => {
  const put = fixed(3, { spot: { after: id(9) } });
  expect(only(shownSets(rowsOf([1, 2, 3, 4]), [put], []))).toEqual(ids(1, 2, 3, 4));
});
