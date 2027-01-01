import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import type { Onward } from "@/features/properties";

import { focusStill } from "@/lib/focus";
import type { Column } from "../columns";
import { type Cell, type Cursor, firstCell, type Grid, kept, moved, only, rangeOf } from "./cursor";
import type { GridAction } from "./keys";
import type { Line } from "./lines";

export interface Editing {
  cell: Cell;
  start: string | null;
}

type Moving = Extract<GridAction, { do: "move" | "jump" | "page" | "next" }>;

const onwards: Record<Exclude<Onward, "stay" | "away">, Moving> = {
  down: { do: "move", lines: 1, columns: 0, extends: false },
  next: { do: "next", by: 1 },
  before: { do: "next", by: -1 },
};

const isSame = (one: Cell, other: Cell) => one.line === other.line && one.column === other.column;

/**
 * Where the person is in a table, and whether they are writing there. The place is a cell of a row and not a number, so it
 * goes along when rows come and go around it.
 */
export function useGrid(lines: readonly Line[], columns: readonly Column[], page: number) {
  const grid = useMemo<Grid>(() => ({ lines, columns, page }), [lines, columns, page]);
  const [before, setBefore] = useState(grid);
  const [wanted, setCursor] = useState<Cursor | null>(null);
  const [editing, setEditing] = useState<Editing | null>(null);
  const box = useRef<HTMLDivElement>(null);
  /** Whether the focus goes to the cell once it is drawn. */
  const takes = useRef(false);

  let cursor = wanted;
  if (before !== grid) {
    setBefore(grid);
    cursor = wanted === null ? null : kept(grid, before, wanted);
    if (cursor !== wanted) setCursor(cursor);
    // The cell is gone in which somebody was writing. What they wrote is kept.
    const isThere =
      editing === null ||
      (lines.some(({ key }) => key === editing.cell.line) &&
        columns.some(({ id }) => id === editing.cell.column));
    if (!isThere) setEditing(null);
  }
  const first = useMemo(() => firstCell(grid), [grid]);
  const shown = cursor ?? (first === null ? null : only(first));

  const focus = useCallback(() => {
    focusStill(box.current?.querySelector<HTMLElement>("[data-active]"));
  }, []);
  useEffect(() => {
    if (!takes.current || editing !== null) return;
    takes.current = false;
    focus();
  });

  const go = useCallback((next: Cursor) => {
    takes.current = true;
    setCursor(next);
  }, []);
  /** Moves with a key. `false` when that leads out of the table. */
  const move = (action: Moving): boolean => {
    if (shown === null) return false;
    const next = moved(grid, shown, action);
    if (next !== null) go(next);
    return next !== null;
  };
  return {
    box,
    grid,
    cursor: shown,
    /** Whether somebody has been in the table at all: before that nothing is marked in it. */
    isUsed: cursor !== null,
    editing,
    range: shown === null ? null : rangeOf(grid, shown),
    go,
    move,
    edit: (cell: Cell, start: string | null) => {
      setCursor(only(cell));
      setEditing({ cell, start });
    },
    /**
     * The editor is done. The focus is in the table again, on the cell or on the one that the person goes on to,
     * unless they have gone elsewhere with it.
     */
    done: (cell: Cell, onward: Onward) => {
      // An editor that ends late has nothing to say about the one that is open by now.
      const isOther = editing !== null && !isSame(editing.cell, cell);
      if (isOther) return;
      setEditing(null);
      if (onward === "away") {
        // A press that has opened the cell has asked for the focus as well.
        takes.current = false;
        return;
      }
      const from = only(cell);
      go(onward === "stay" ? from : (moved(grid, from, onwards[onward]) ?? from));
    },
    focus,
  };
}

export type GridState = ReturnType<typeof useGrid>;
