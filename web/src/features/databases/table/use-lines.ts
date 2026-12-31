import { useMemo, useState } from "react";

import type { GroupKey, Person } from "@/api/types";
import { sayLook } from "@/api/views";
import { TITLE } from "@/features/properties";
import { NARROW_QUERY, useMediaQuery } from "@/lib/useMediaQuery";

import { type Column, shownColumns } from "../columns";
import { useShown } from "../context";
import { type Line, linesOf } from "./lines";

const nobody: readonly Person[] = [];

export interface TableLines {
  columns: readonly Column[];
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
        // The first column stays in sight, and has to leave the others some room.
        return { ...column, width: isNarrow && column.id === TITLE ? Math.min(width, 180) : width };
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
  const seen = useMemo(() => {
    if (!database.columns.some(({ kind }) => kind === "person")) return nobody;
    const ids = rows.sets.flatMap((set) => set.ids);
    return ids.flatMap((id) =>
      (rows.rowOf(id)?.values ?? []).flatMap(({ value }) =>
        value?.kind === "person" ? value.people : [],
      ),
    );
  }, [database.columns, rows]);
  const fold = (set: GroupKey) => {
    const next = folded.includes(set) ? folded.filter((one) => one !== set) : [...folded, set];
    if (!editable) setOwnFolds(next);
    else void setup.look(view, sayLook({ folded: next }), { folded: next });
  };
  return { columns, lines, linesNow, folded, fold, seen, pull };
}
