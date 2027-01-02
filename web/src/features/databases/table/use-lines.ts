import { useCallback, useMemo, useState } from "react";

import type { GroupKey, Person } from "@/api/types";
import { TITLE } from "@/features/properties";
import { NARROW_QUERY, useMediaQuery } from "@/lib/useMediaQuery";

import { type Column, shownColumns, withFolded } from "../columns";
import { useShown } from "../context";
import { peopleIn } from "../rows/people";
import { few } from "./few";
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
  /** Whether there are more lines than those. */
  isCut: boolean;
  /** Has a line drawn, wherever it is, where not all of them are. */
  keep: (key: string) => void;
  /** Everybody who is named in the rows that are here. */
  seen: readonly Person[];
  /** A column is being pulled wider or narrower, and only here so far. */
  pull: (column: { id: string; width: number } | null) => void;
}

/** What a table shows, as lines and columns. */
export function useLines(): TableLines {
  const { database, view, sheet, rows, setup, editable, inText } = useShown();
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
  const [kept, setKept] = useState<ReadonlySet<string>>(new Set());
  const isFew = inText !== null;
  const all = useMemo(
    () => linesOf({ sets: rows.sets, folded, mayAdd: editable }),
    [rows.sets, folded, editable],
  );
  const lines = useMemo(() => (isFew ? few(all, kept) : all), [all, isFew, kept]);
  /** Has a line drawn in a text as well that is further down than the others: the person has just put it there. */
  const keep = useCallback(
    (key: string) => {
      // On the page of the database all of them are.
      if (isFew) setKept((now) => (now.has(key) ? now : new Set([...now, key])));
    },
    [isFew],
  );
  const linesNow = () => {
    const now = linesOf({ sets: sheet.view().sets, folded, mayAdd: editable });
    // What somebody pastes goes over nothing that they do not see.
    return isFew ? few(now, kept) : now;
  };
  const seen = useMemo(() => peopleIn(database, rows), [database, rows]);
  const fold = (set: GroupKey) => {
    const isFolded = !folded.includes(set);
    if (!editable) setOwnFolds(withFolded(folded, set, isFolded));
    else void setup.look(view, (now) => ({ folded: withFolded(now.folded, set, isFolded) }));
  };
  return {
    columns,
    lines,
    linesNow,
    folded,
    fold,
    seen,
    pull,
    keep,
    isCut: lines.length < all.length,
  };
}
