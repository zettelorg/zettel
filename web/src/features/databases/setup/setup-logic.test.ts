import { describe, expect, it } from "vitest";

import { readDay } from "@/api/days";
import type { RowTest } from "@/api/types";

import { inOrder, movedColumn, shownColumns, withWidth } from "../columns";
import {
  aDatabase,
  aView,
  columns,
  doing,
  due,
  isPaid,
  points,
  status,
  todo,
  who,
} from "@/test/databases/things";
import { fromStart } from "./from-filters";
import { aboutIn, besideText, firstTest, isWhole, testBy, wayOf, waysFor } from "./tests";

const database = aDatabase();

describe("a filter as a sentence", () => {
  it("has ways to compare for every kind of column, each of which it knows again", () => {
    for (const property of [null, ...columns]) {
      for (const way of waysFor(property)) {
        expect(wayOf(property, testBy(property, way))?.id, `${property?.name} ${way.label}`).toBe(
          way.id,
        );
      }
    }
  });

  it("keeps what it compares with, if the new way takes the same", () => {
    const [contains, , exactly, , , isEmpty] = waysFor(columns[3] ?? null);
    if (contains === undefined || exactly === undefined) throw new Error("ways");
    const test: RowTest = { ...testBy(columns[3] ?? null, contains), value: "seed" };
    expect(testBy(columns[3] ?? null, exactly, test).value).toBe("seed");
    expect(isEmpty && testBy(columns[3] ?? null, isEmpty, test).value).toBeUndefined();
  });

  it("changes no rows as long as it is only begun", () => {
    expect(isWhole(firstTest(status), status)).toBe(false);
    expect(isWhole({ property: status.id, is: "any_of", value: [todo.id] }, status)).toBe(true);
    expect(isWhole(firstTest(isPaid), isPaid)).toBe(true);
    expect(isWhole(firstTest(null), null)).toBe(false);
  });

  it("names things and days", () => {
    const name = (id: string) => (id === todo.id ? "To do" : "?");
    expect(besideText({ property: status.id, is: "any_of", value: [todo.id] }, status, name)).toBe(
      "To do",
    );
    expect(besideText({ property: due.id, is: "exactly", value: "today" }, due, name)).toBe("");
    expect(besideText({ property: due.id, is: "after", value: "2020-05-01" }, due, name)).toMatch(
      /2020/,
    );
  });

  it("is of nothing here if a program has set it for something else", () => {
    expect(aboutIn(database, { field: "created_at" })).toBeUndefined();
    expect(aboutIn(database, { field: "title" })).toBeNull();
    expect(aboutIn(database, { property: "Status" })).toEqual(status);
  });
});

describe("a new row", () => {
  const filters: RowTest[] = [
    { property: status.id, is: "any_of", value: [doing.id] },
    { property: isPaid.id, is: "exactly", value: true },
    { property: points.id, is: "above", value: 3 },
  ];

  it("has what the filters leave no choice about", () => {
    const start = fromStart(database, { filters, fits: "all" }, null);
    expect(start.said).toEqual({ [status.id]: doing.id, [isPaid.id]: true });
    expect(start.values.map(({ name }) => name)).toEqual(["Status", "Paid"]);
  });

  it("has nothing of them if any one is enough, or if a filter names several", () => {
    expect(fromStart(database, { filters, fits: "any" }, null).said).toEqual({});
    const two: RowTest = { property: status.id, is: "any_of", value: [doing.id, todo.id] };
    expect(fromStart(database, { filters: [two], fits: "all" }, null).said).toEqual({});
  });

  it("is in the group that it was made in, whatever the filters say", () => {
    const group = { property: status, value: todo.id };
    expect(fromStart(database, { filters, fits: "all" }, group).said).toMatchObject({
      [status.id]: todo.id,
    });
    const ana = { property: who, value: ["someone"] };
    expect(fromStart(database, { filters: [], fits: "all" }, ana)).toEqual({
      values: [],
      said: { [who.id]: ["someone"] },
    });
  });

  it("is on the day that a filter is about", () => {
    const today: RowTest = { property: due.id, is: "exactly", value: "today" };
    const { said } = fromStart(database, { filters: [today], fits: "all" }, null);
    expect(readDay(String(said[due.id]))).not.toBeNull();
  });
});

describe("the columns of a view", () => {
  it("are those that it names first, then the others, without the hidden ones", () => {
    const view = aView(1, { column_order: [points.id], hidden: [due.id] });
    const names = shownColumns(database, view).map(({ property }) => property?.name ?? "Name");
    expect(names).toEqual(["Name", "Points", "Status", "Notes", "Who", "Paid"]);
  });

  it("go before another one, or to the end", () => {
    const order = inOrder(database, aView(1)).map(({ id }) => id);
    expect(movedColumn(order, points.id, status.id).slice(0, 2)).toEqual([points.id, status.id]);
    expect(movedColumn(order, status.id, null).at(-1)).toBe(status.id);
    expect(movedColumn(order, status.id, status.id)).toEqual(order);
  });

  it("are as wide as somebody pulls them, within what the server takes", () => {
    const view = aView(1, { widths: [{ field: "title", width: 300 }] });
    expect(withWidth(view, status.id, 12.4)).toEqual([
      { field: "title", width: 300 },
      { property: status.id, width: 40 },
    ]);
    expect(withWidth(view, "title", 99_999)).toEqual([{ field: "title", width: 2000 }]);
  });
});
