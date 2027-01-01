import { clamp } from "@/lib/clamp";
import type { ColumnId } from "@/features/properties";

import type { Column } from "../columns";
import type { GridAction } from "./keys";
import type { Line } from "./lines";

/** The line above all others, with the names of the columns. */
export const HEADER = "header";

/** A cell, by what it is of: whatever comes and goes around it, it is the same one. */
export interface Cell {
  line: string;
  column: ColumnId;
}

/** Where the person is in a table. */
export interface Cursor {
  at: Cell;
  /** The other corner of what is marked. The same as `at` for one cell. */
  to: Cell;
}

export interface Grid {
  lines: readonly Pick<Line, "key">[];
  columns: readonly Pick<Column, "id">[];
  /** How many lines are in view. */
  page: number;
}

/** A place in the grid by numbers. The header is line -1. */
interface Point {
  line: number;
  column: number;
}

function pointOf({ lines, columns }: Grid, { line, column }: Cell): Point | null {
  const at = line === HEADER ? -1 : lines.findIndex(({ key }) => key === line);
  const column_ = columns.findIndex(({ id }) => id === column);
  return (at < 0 && line !== HEADER) || column_ < 0 ? null : { line: at, column: column_ };
}

function cellAt({ lines, columns }: Grid, { line, column }: Point): Cell | null {
  const key = line < 0 ? HEADER : lines[Math.min(line, lines.length - 1)]?.key;
  const id = columns[clamp(column, 0, columns.length - 1)]?.id;
  return key === undefined || id === undefined ? null : { line: key, column: id };
}

export const only = (cell: Cell): Cursor => ({ at: cell, to: cell });

/** The first cell: of the first line, or the header of a table without one. */
export const firstCell = (grid: Grid): Cell | null => cellAt(grid, { line: 0, column: 0 });

type Moving = Extract<GridAction, { do: "move" | "jump" | "page" | "next" }>;

function target(grid: Grid, from: Point, action: Moving): Point | null {
  const last = { line: grid.lines.length - 1, column: grid.columns.length - 1 };
  switch (action.do) {
    case "move":
      return {
        line: clamp(from.line + action.lines, -1, last.line),
        column: clamp(from.column + action.columns, 0, last.column),
      };
    case "page":
      return {
        ...from,
        line: clamp(from.line + action.by * Math.max(1, grid.page - 1), 0, last.line),
      };
    case "next": {
      const column = from.column + action.by;
      return column < 0 || column > last.column ? null : { ...from, column };
    }
    case "jump":
      switch (action.to) {
        case "row_start":
          return { ...from, column: 0 };
        case "row_end":
          return { ...from, column: last.column };
        case "start":
          return { line: 0, column: 0 };
        case "end":
          return last;
        case "top":
          return { ...from, line: 0 };
        case "bottom":
          return { ...from, line: last.line };
      }
  }
}

/**
 * Where a key leads. `null`: out of the table. With `extends` the corner goes, and the cell stays that one began at. A
 * range is of rows, so it never has the header in it.
 */
export function moved(grid: Grid, cursor: Cursor, action: Moving): Cursor | null {
  const isExtended = "extends" in action && action.extends;
  const from = pointOf(grid, isExtended ? cursor.to : cursor.at);
  if (from === null) return cursor;
  const point = target(grid, from, action);
  if (point === null) return null;
  const cell = cellAt(grid, isExtended ? { ...point, line: Math.max(0, point.line) } : point);
  if (cell === null) return cursor;
  return isExtended ? { ...cursor, to: cell } : only(cell);
}

/** The lines and columns that are marked, the first and the last of each. `null` if the cell is gone. */
export function rangeOf(
  grid: Grid,
  { at, to }: Cursor,
): { lines: readonly [number, number]; columns: readonly [number, number] } | null {
  const [one, other] = [pointOf(grid, at), pointOf(grid, to) ?? pointOf(grid, at)];
  if (one === null || other === null) return null;
  const between = (a: number, b: number) => [Math.min(a, b), Math.max(a, b)] as const;
  return { lines: between(one.line, other.line), columns: between(one.column, other.column) };
}

/**
 * The cursor after the table has changed: the same cell if it is there. If its row or its column is gone, the one that has
 * taken its place, so that the keyboard goes on where it was.
 */
export function kept(grid: Grid, before: Grid, cursor: Cursor): Cursor | null {
  if (pointOf(grid, cursor.at) !== null) {
    return pointOf(grid, cursor.to) === null ? only(cursor.at) : cursor;
  }
  const was = pointOf(before, cursor.at);
  const cell = cellAt(grid, was ?? { line: 0, column: 0 });
  return cell === null ? null : only(cell);
}
