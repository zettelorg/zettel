import type { GroupKey, PageId, RowsGroup } from "@/api/types";

import type { ShownSet } from "../rows/shown";

/** One line of a table, all of one height. */
export type Line =
  | { is: "group"; key: string; set: GroupKey; group: RowsGroup; isFolded: boolean }
  | { is: "row"; key: string; set: GroupKey; id: PageId }
  /** A row that is there and has not been read yet. `at` is its place in its list. */
  | { is: "missing"; key: string; set: GroupKey; at: number }
  /** Where a new row is typed. */
  | { is: "new"; key: string; set: GroupKey };

export const rowKey = (set: GroupKey, id: PageId): string => `${set}/${id}`;
export const newKey = (set: GroupKey): string => `${set}/new`;

export interface LinesOf {
  sets: readonly ShownSet[];
  folded: readonly GroupKey[];
  /** Whether the reader can make rows. */
  mayAdd: boolean;
}

/** Everything that a table shows, one line after the other. */
export function linesOf({ sets, folded, mayAdd }: LinesOf): Line[] {
  return sets.flatMap(({ key: set, group, ids, missing, tail }): Line[] => {
    const isFolded = group !== null && folded.includes(set);
    const head: Line[] =
      group === null ? [] : [{ is: "group", key: `${set}/group`, set, group, isFolded }];
    if (isFolded) return head;
    const row = (id: PageId): Line => ({ is: "row", key: rowKey(set, id), set, id });
    return [
      ...head,
      ...ids.map(row),
      ...Array.from({ length: missing }, (_, at): Line => ({
        is: "missing",
        key: `${set}/#${at}`,
        set,
        at: ids.length + at,
      })),
      ...tail.map(row),
      ...(mayAdd ? [{ is: "new", key: newKey(set), set } as const] : []),
    ];
  });
}
