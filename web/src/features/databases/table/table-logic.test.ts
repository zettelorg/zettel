import { describe, expect, it } from "vitest";

import { testId } from "@/test/ids";

import { fromTable, layOut, toTable } from "./clip";
import { type Cursor, type Grid, HEADER, kept, moved, only, rangeOf } from "./cursor";
import { landingAt } from "./drop";
import { gridAction, type Pressed } from "./keys";
import { linesOf, type Line } from "./lines";
import { pushedBy } from "./use-anchor";

const press = (key: string, held: Partial<Pressed> = {}) =>
  gridAction({ key, shiftKey: false, altKey: false, ctrlKey: false, metaKey: false, ...held });

const [a, b, c] = [1, 2, 3].map((n) => testId("PropertyId", n));
const column = (n: number) => testId("PropertyId", n);
const grid: Grid = {
  lines: ["1", "2", "3", "4"].map((key) => ({ key })),
  columns: [{ id: "title" }, { id: column(1) }, { id: column(2) }],
  page: 3,
};
const at = (line: string, id: Cursor["at"]["column"]) => only({ line, column: id });

describe("a key in a table", () => {
  it.each([
    ["ArrowDown", {}, { do: "move", lines: 1, columns: 0, extends: false }],
    ["ArrowLeft", { shiftKey: true }, { do: "move", lines: 0, columns: -1, extends: true }],
    ["ArrowDown", { ctrlKey: true }, { do: "jump", to: "bottom", extends: false }],
    ["ArrowUp", { altKey: true }, { do: "shift_row", by: -1 }],
    ["Tab", {}, { do: "next", by: 1 }],
    ["Tab", { shiftKey: true }, { do: "next", by: -1 }],
    ["Enter", {}, { do: "press" }],
    ["Enter", { metaKey: true }, { do: "open" }],
    ["x", {}, { do: "edit", start: "x" }],
    ["X", { shiftKey: true }, { do: "edit", start: "X" }],
    ["é", {}, { do: "edit", start: "é" }],
    // A browser says of AltGr that both are held.
    ["@", { ctrlKey: true, altKey: true }, { do: "edit", start: "@" }],
    ["z", { ctrlKey: true }, { do: "undo" }],
    ["Z", { metaKey: true, shiftKey: true }, { do: "redo" }],
    ["y", { ctrlKey: true }, { do: "redo" }],
    ["Delete", {}, { do: "clear" }],
  ] as const)("%s with %j", (key, held, action) => expect(press(key, held)).toEqual(action));

  it.each([
    ["c", { ctrlKey: true }],
    ["v", { metaKey: true }],
    ["ArrowLeft", { altKey: true }],
    ["d", { altKey: true }],
    ["Shift", { shiftKey: true }],
    ["F5", {}],
  ])("%s with %j is the browser's", (key, held) => expect(press(key, held)).toBeNull());
});

describe("the cell that somebody is in", () => {
  it("stops at the edges, and goes up to the names of the columns", () => {
    const up = { do: "move", lines: -1, columns: 0, extends: false } as const;
    expect(moved(grid, at("1", "title"), up)).toEqual(at(HEADER, "title"));
    expect(moved(grid, at(HEADER, "title"), up)).toEqual(at(HEADER, "title"));
    const right = { do: "move", lines: 0, columns: 1, extends: false } as const;
    expect(moved(grid, at("1", column(2)), right)).toEqual(at("1", column(2)));
  });

  it("leaves the table with Tab behind the last cell of a row", () => {
    const next = { do: "next", by: 1 } as const;
    expect(moved(grid, at("2", column(1)), next)).toEqual(at("2", column(2)));
    expect(moved(grid, at("2", column(2)), next)).toBeNull();
    expect(moved(grid, at("2", "title"), { do: "next", by: -1 })).toBeNull();
  });

  it("marks a range from where it stands, without the header", () => {
    const up = { do: "jump", to: "top", extends: true } as const;
    const marked = moved(grid, at("3", column(1)), up);
    expect(marked).toEqual({
      at: { line: "3", column: column(1) },
      to: { line: "1", column: column(1) },
    });
    if (marked === null) return;
    const wider = moved(grid, marked, { do: "move", lines: -1, columns: 1, extends: true });
    expect(wider && rangeOf(grid, wider)).toEqual({ lines: [0, 2], columns: [1, 2] });
  });

  it("is the same one when rows come above it, and its neighbour when its row goes", () => {
    const more = { ...grid, lines: [{ key: "0" }, ...grid.lines] };
    expect(kept(more, grid, at("3", "title"))).toEqual(at("3", "title"));
    const fewer = { ...grid, lines: grid.lines.filter(({ key }) => key !== "3") };
    expect(kept(fewer, grid, at("3", "title"))).toEqual(at("4", "title"));
    const last = { ...grid, lines: grid.lines.slice(0, 1) };
    expect(kept(last, grid, at("4", column(1)))).toEqual(at("1", column(1)));
  });
});

describe("the lines of a table", () => {
  const row = (n: number) => testId("PageId", n);
  const group = { group: "x", value: "x", name: "X", count: 5, next: null };

  it("have a place for every row that is not read yet, and one to type a new row in", () => {
    const set = { key: "", group: null, count: 4, ids: [row(1)], missing: 2, tail: [row(9)] };
    const lines = linesOf({ sets: [set], folded: [], mayAdd: true });
    expect(lines.map(({ is }) => is)).toEqual(["row", "missing", "missing", "row", "new"]);
    expect(new Set(lines.map(({ key }) => key)).size).toBe(5);
  });

  it("show of a folded group its name alone", () => {
    const set = { key: "x", group, count: 5, ids: [row(1)], missing: 4, tail: [] };
    const lines = linesOf({ sets: [set], folded: ["x"], mayAdd: true });
    expect(lines).toEqual([{ is: "group", key: "x/group", set: "x", group, isFolded: true }]);
  });
});

describe("a table on the clipboard", () => {
  it("is read as a spreadsheet writes it", () => {
    expect(fromTable('Name\tDue\r\n"two\nlines"\t2026-05-01\r\n')).toEqual([
      ["Name", "Due"],
      ["two\nlines", "2026-05-01"],
    ]);
    expect(fromTable("one")).toEqual([["one"]]);
    expect(fromTable("a\t\t")).toEqual([["a", "", ""]]);
    expect(fromTable('5" pipe\t"open')).toEqual([['5" pipe', '"open']]);
  });

  it("comes back as it was, whatever is in it", () => {
    const signs = ["a", "\t", "\n", '"', " ", "ß", ""];
    let seed = 7;
    const next = (count: number) =>
      (seed = (seed * 1_103_515_245 + 12_345) % 2_147_483_648) % count;
    for (let turn = 0; turn < 500; turn += 1) {
      const width = 1 + next(4);
      const rows = Array.from({ length: 1 + next(4) }, () =>
        Array.from({ length: width }, () =>
          Array.from({ length: next(5) }, () => signs[next(signs.length)]).join(""),
        ),
      );
      // An empty last line is what a spreadsheet ends with, and is taken for that.
      if (rows.length > 1 && rows.at(-1)?.join("") === "" && width === 1) continue;
      expect(fromTable(toTable(rows))).toEqual(rows);
    }
  });

  it("goes over the cells from the marked one on, and into new rows below", () => {
    const laid = layOut(
      [
        ["1", "2", "3"],
        ["4", "5", "6"],
      ],
      {
        lines: ["x"],
        columns: [a, b],
        marked: { lines: 1, columns: 1 },
      },
    );
    expect(laid.cells).toEqual([
      { line: "x", column: a, text: "1" },
      { line: "x", column: b, text: "2" },
    ]);
    expect(laid.more).toEqual([
      [
        { column: a, text: "4" },
        { column: b, text: "5" },
      ],
    ]);
  });

  it("puts one thing into every cell that is marked", () => {
    const laid = layOut([["7"]], {
      lines: ["x", "y", "z"],
      columns: [a, b, c],
      marked: { lines: 2, columns: 2 },
    });
    expect(laid.cells.map(({ line, column }) => [line, column])).toEqual([
      ["x", a],
      ["x", b],
      ["y", a],
      ["y", b],
    ]);
    expect(laid.more).toEqual([]);
  });
});

describe("what is in view while others change the table", () => {
  const line = (n: number): Line => ({ is: "row", key: `${n}`, set: "", id: testId("PageId", n) });
  const lines = (...numbers: number[]) => numbers.map(line);
  const all = lines(1, 2, 3, 4, 5, 6);
  const inView = { first: 2, count: 3 };

  it("goes along by as much as what came or went above it", () => {
    expect(pushedBy(all, lines(8, 9, 1, 2, 3, 4, 5, 6), null, inView)).toBe(2);
    expect(pushedBy(all, lines(2, 3, 4, 5, 6), null, inView)).toBe(-1);
    expect(pushedBy(all, lines(1, 2, 3, 4, 5, 9, 6), null, inView)).toBe(0);
  });

  it("goes by the row that somebody is in, if that is in view", () => {
    const now = lines(1, 2, 3, 9, 4, 5, 6);
    expect(pushedBy(all, now, "5", inView)).toBe(1);
    expect(pushedBy(all, now, "6", inView)).toBe(0);
  });

  it("stays where it is when the first row in view has gone itself", () => {
    expect(pushedBy(all, lines(1, 2, 4, 5, 6), null, inView)).toBe(0);
  });

  it("does not go along with a row that the person sends away, even the one that they are in", () => {
    const put = testId("PageId", 3);
    // The first one in view leaves, and the others close up.
    expect(pushedBy(all, lines(1, 2, 4, 5, 6, 3), "3", inView, put)).toBe(-1);
    expect(pushedBy(all, lines(3, 1, 2, 4, 5, 6), "3", inView, put)).toBe(0);
  });
});

describe("where a row goes that is let go over a line", () => {
  const id = (n: number) => testId("PageId", n);
  const set = (
    key: string,
    numbers: number[],
    more: { missing?: number; tail?: number[] } = {},
  ) => ({
    key,
    group: null,
    count: 9,
    ids: numbers.map(id),
    missing: more.missing ?? 0,
    tail: (more.tail ?? []).map(id),
  });
  const sets = [set("a", [1, 2, 3]), set("b", [4], { missing: 5, tail: [5] })];
  const row = (key: string, n: number): Line => ({ is: "row", key: `${n}`, set: key, id: id(n) });
  const byHand = { sets, isOrdered: true };
  const spotOver = (line: Line, half: "above" | "below", n = 2) =>
    landingAt(line, half, { id: id(n), from: "a", all: [id(n)] }, byHand)?.spot;

  it("is beside that row, without counting itself", () => {
    expect(spotOver(row("a", 1), "above")).toBe("start");
    expect(spotOver(row("a", 1), "below")).toEqual({ after: id(1) });
    expect(spotOver(row("a", 3), "above")).toEqual({ after: id(1) });
    expect(spotOver(row("a", 3), "below")).toEqual({ after: id(3) });
    expect(spotOver(row("a", 2), "below")).toEqual({ after: id(1) });
  });

  it("is the same for several that go together, and where they are over one of them", () => {
    const over = (n: number, half: "above" | "below") =>
      landingAt(
        row("c", n),
        half,
        { id: id(3), from: "c", all: [id(2), id(3)] },
        {
          sets: [set("c", [1, 2, 3, 4])],
          isOrdered: true,
        },
      )?.spot;
    expect(over(1, "above")).toBe("start");
    expect(over(4, "above")).toEqual({ after: id(1) });
    expect(over(4, "below")).toEqual({ after: id(4) });
    expect([over(2, "below"), over(3, "above"), over(3, "below")]).toEqual(
      Array(3).fill({ after: id(1) }),
    );
  });

  it("is the end below rows that nobody has read, and nowhere among those", () => {
    expect(spotOver(row("b", 5), "above")).toBe("end");
    const missing: Line = { is: "missing", key: "b/m", set: "b", at: 1 };
    expect(landingAt(missing, "above", { id: id(2), from: "a", all: [id(2)] }, byHand)).toBeNull();
  });

  it("is another group as a whole where something sorts the rows", () => {
    const sorted = { sets, isOrdered: false };
    expect(landingAt(row("b", 4), "below", { id: id(2), from: "a", all: [id(2)] }, sorted)).toEqual(
      {
        set: "b",
        spot: "start",
        mark: { key: "b/group", edge: "into" },
      },
    );
  });
});
