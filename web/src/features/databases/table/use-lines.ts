import { useMemo, useState } from "react";

import type { GroupKey, Person } from "@/api/types";
import { TITLE } from "@/features/properties";
import { NARROW_QUERY, useMediaQuery } from "@/lib/useMediaQuery";

import { type Column, shownColumns, withFolded } from "../columns";
import { useShown } from "../context";
import { peopleIn } from "../rows/people";
import { type Line, linesOf } from "./lines";

/** A column on this screen. `wide` is how wide the view has it, for whoever changes that. */
export type DrawnColumn = Column & { wide: number };

export interface TableLines {
  columns: readonly DrawnColumn[];
  lines: readonly Line[];
  folded: readonly GroupKey[];
  fold: (set: GroupKey) => void;
  /** The lines as they are at this moment. */
  linesNow: () => readonly Line[];
  /** Everybody who is named in the rows that are here. */
  seen: readonly Person[];
  /** A column is being pulled wider or narrower, and only here so far. */
  pull: (column: { id: string; width: number } | null) => void;
}

/** What a table shows, as lines and columns. */
export function useLines(): TableLines {
  const { database, view, sheet, rows, setup, editable } = useShown();
  const isNarrow = useMediaQuery(NARROW_QUERY);
  const [pulled, pull] = useState<{ id: string; width: number } | null>(null);
  const columns = useMemo(
    () =>
      shownColumns(database, view).map((column) => {
        const width = column.id === pulled?.id ? pulled.width : column.width;
        // The first column stays in sight, and has to leave the others some room. That is of this screen, and not of the view.
        const drawn = isNarrow && column.id === TITLE ? Math.min(width, 180) : width;
        return { ...column, width: drawn, wide: width };
      }),
    [database, view, pulled, isNarrow],
  );
  // Whoever may not change the view folds for themselves.
  const [ownFolds, setOwnFolds] = useState<readonly GroupKey[] | null>(null);
  const folded = ownFolds ?? view.folded;
  const lines = useMemo(
    () => linesOf({ sets: rows.sets, folded, mayAdd: editable }),
    [rows.sets, folded, editable],
  );
  const linesNow = () => linesOf({ sets: sheet.view().sets, folded, mayAdd: editable });
  const seen = useMemo(() => peopleIn(database, rows), [database, rows]);
  const fold = (set: GroupKey) => {
    const isFolded = !folded.includes(set);
    if (!editable) setOwnFolds(withFolded(folded, set, isFolded));
    else void setup.look(view, (now) => ({ folded: withFolded(now.folded, set, isFolded) }));
  };
  return { columns, lines, linesNow, folded, fold, seen, pull };
}
