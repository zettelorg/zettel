import { useMemo } from "react";

import type { RowList } from "./drop-target";
import type { PageRow } from "./rows";
import {
  isSelectable,
  nothing,
  ranged,
  selectedRows,
  toggled,
  topmost,
  type SelectIntent,
} from "./selection";
import type { TreeUi } from "./use-tree-ui";

/** What the list of rows needs, so that more than one of them can be selected. */
export interface Selecting {
  /**
   * Picks a row, or lets go of all of them. `focused` is the row that had focus when a key was
   * pressed, and `null` for a click. Says whether there was anything to do.
   */
  select: (intent: SelectIntent, focused: string | null) => boolean;
}

export interface Selected extends Selecting {
  /** Whether the row is selected. */
  has: (key: string) => boolean;
  /** How many rows are. */
  count: number;
  /**
   * The pages that are meant by what is done with `row`: all that are selected if it is one of
   * several, without those below another one, and else the page itself.
   */
  meant: (row: PageRow) => readonly PageRow[];
  /** Lets go of the selection if the row `key` is not in it: what is done is about that one alone. */
  leaveFor: (key: string) => void;
}

/** The selected pages of the sidebar's tree. A range starts at the page on screen, `current`. */
export function useSelecting(
  { selection, select }: { selection: TreeUi["selection"]; select: TreeUi["select"] },
  list: RowList,
  current: string | null,
): Selected {
  return useMemo(() => {
    const rows = selectedRows(list, selection);
    const keys = new Set(rows.map(({ key }) => key));
    const startFor = (focused: string | null, to: string) => {
      const isGoingOn = focused === null ? keys.size > 0 : keys.has(focused);
      return (isGoingOn ? selection.anchor : (focused ?? current)) ?? to;
    };
    return {
      has: (key) => keys.has(key),
      count: rows.length,
      meant: (row) => (keys.has(row.key) ? topmost(list.tree, rows) : [row]),
      leaveFor: (key) => {
        if (!keys.has(key)) select(nothing);
      },
      select: (intent, focused) => {
        switch (intent.do) {
          case "clear":
            select(nothing);
            return rows.length > 0;
          case "range":
            select(ranged(list, startFor(focused, intent.key), intent.key));
            return true;
          case "toggle": {
            const row = list.rows[list.index.get(intent.key) ?? -1];
            if (row === undefined || !isSelectable(row)) return false;
            select(toggled({ keys, anchor: selection.anchor }, intent.key));
            return true;
          }
        }
      },
    };
  }, [selection, select, list, current]);
}
