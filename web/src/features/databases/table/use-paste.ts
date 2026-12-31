import { useCallback } from "react";

import { asPageTitle } from "@/api/single-line";
import type { GroupKey, PageId, Property, WorkspaceId } from "@/api/types";
import { sayValue } from "@/api/values";
import {
  type Change,
  type Known,
  makeOption,
  plainText,
  type Read,
  readValue,
  TITLE,
} from "@/features/properties";
import { showToast } from "@/ui";

import type { Column } from "../columns";
import type { Desk, NewRowPlace } from "../desk";
import type { Sheet } from "../rows/sheet";
import { fromTable, layOut, toTable } from "./clip";
import type { GridState } from "./use-grid";
import type { Line } from "./lines";

/** The most rows that one paste makes. Each is a page of its own, and is made by itself. */
export const MOST_NEW_ROWS = 200;

interface Around {
  workspace: WorkspaceId;
  desk: Desk;
  sheet: Sheet;
  grid: GridState;
  lines: readonly Line[];
  columns: readonly Column[];
  known: Known;
  placeOf: (set: GroupKey) => NewRowPlace;
}

const rowsIn = (lines: readonly Line[]) =>
  lines.flatMap((line) => (line.is === "row" ? [line] : []));

const titleRead = (text: string): Read => {
  const title = asPageTitle(text);
  return { is: "value", value: title === "" ? null : { kind: "text", text: title } };
};

/** Reads what goes into cells, and makes the options first that there are not yet. */
class Reader {
  readonly #workspace: WorkspaceId;
  readonly #known: Known;
  /** The columns with the options that were made meanwhile. */
  readonly #properties = new Map<string, Property>();
  readonly problems: string[] = [];

  constructor(workspace: WorkspaceId, known: Known) {
    this.#workspace = workspace;
    this.#known = known;
  }

  async read(column: Column, text: string) {
    if (column.property === null) return titleRead(text);
    const property = this.#properties.get(column.id) ?? column.property;
    const read = readValue(text, property, this.#known);
    if (read.is !== "new_options") return read;
    const options = [...(property.options ?? [])];
    for (const name of read.names)
      options.push(await makeOption(this.#workspace, property.id, name));
    const now = { ...property, options };
    this.#properties.set(column.id, now);
    return readValue(text, now, this.#known);
  }

  /** The value, or `undefined` with a word about it for a text that is none. */
  async value(column: Column, text: string) {
    const read = await this.read(column, text);
    if (read.is === "value") return read.value;
    this.problems.push(read.is === "wrong" ? read.why : `“${text}” is no option.`);
    return undefined;
  }

  /** A row that is made of some cells, with what its place gives it anyway. */
  async newRow(
    place: NewRowPlace,
    cells: readonly { column: Column; text: string }[],
  ): Promise<{ title: string; place: NewRowPlace }> {
    const said = { ...place.said };
    const values = [...place.values];
    let title = "";
    for (const { column, text } of cells) {
      const { id, property } = column;
      if (property === null) title = text;
      const value = property === null ? null : await this.value(column, text);
      if (value == null || property === null) continue;
      said[id] = sayValue(value);
      values.push({ property_id: property.id, name: property.name, value });
    }
    return { title, place: { ...place, said, values } };
  }
}

/** Says what did not go in, because nothing in the table shows it. */
function sayProblems(problems: readonly string[], left: number): void {
  if (problems.length === 0 && left === 0) return;
  const [first = ""] = problems;
  const cells = problems.length === 1 ? "One cell was" : `${problems.length} cells were`;
  showToast({
    title: problems.length === 0 ? "Not everything was pasted" : `${cells} not pasted`,
    description: [
      first,
      left > 0
        ? `At most ${MOST_NEW_ROWS} new rows are made at once: ${left} rows are still to be pasted.`
        : "",
    ]
      .filter(Boolean)
      .join(" "),
    tone: "danger",
    timeout: 0,
  });
}

/** Cells that go to the clipboard, and come from it: from this table, or from any spreadsheet. */
export function usePaste(around: Around) {
  const { desk, sheet, grid, lines, columns } = around;
  const { range } = grid;

  /** What is marked, as rows and columns. */
  const marked = useCallback(() => {
    if (range === null) return { rows: [], columns: [] };
    const [from, to] = range.lines;
    const [left, right] = range.columns;
    return {
      rows: rowsIn(lines.slice(Math.max(0, from), to + 1)),
      columns: columns.slice(left, right + 1),
    };
  }, [range, lines, columns]);

  const changeOf = (id: PageId, column: Column, next: Change["next"]): Change => ({
    page: id,
    column: column.id,
    kind: column.property?.kind ?? "text",
    base: sheet.view().valueOf(id, column.id),
    next,
  });

  const copy = (): string => {
    const { rows, columns: which } = marked();
    const { valueOf } = sheet.view();
    return toTable(rows.map(({ id }) => which.map((column) => plainText(valueOf(id, column.id)))));
  };

  const clear = () => {
    const { rows, columns: which } = marked();
    void desk.changeMany(
      rows.flatMap(({ id }) =>
        which
          .map((column) => changeOf(id, column, null))
          // A row keeps its name: without one nobody would find it again.
          .filter(({ column, base }) => column !== TITLE && base !== null),
      ),
    );
  };

  const paste = async (text: string) => {
    const { rows, columns: which } = marked();
    const from = Math.max(0, range?.lines[0] ?? 0);
    const start = lines[from];
    if (start === undefined) return;
    const laid = layOut(fromTable(text), {
      lines: rowsIn(lines.slice(from).filter((line) => line.set === start.set)),
      columns: start.is === "row" ? columns.slice(range?.columns[0] ?? 0) : columns,
      marked: { lines: rows.length, columns: which.length },
    });
    const reader = new Reader(around.workspace, around.known);
    const changes: Change[] = [];
    for (const { line, column, text: cell } of laid.cells) {
      const value = await reader.value(column, cell);
      if (value !== undefined) changes.push(changeOf(line.id, column, value));
    }
    void desk.changeMany(changes);
    for (const cells of laid.more.slice(0, MOST_NEW_ROWS)) {
      const { title, place } = await reader.newRow(around.placeOf(start.set), cells);
      desk.add(sheet, place, title);
    }
    sayProblems(reader.problems, Math.max(0, laid.more.length - MOST_NEW_ROWS));
  };

  return { copy, clear, paste };
}
