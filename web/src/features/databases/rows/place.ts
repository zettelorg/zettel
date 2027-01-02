import type { GroupKey, PageId } from "@/api/types";

import type { ShownSet, Spot } from "./shown";

/** Where a row is, or would go: in which list, and how many rows are above it there. */
export interface RowPlace {
  set: GroupKey;
  at: number;
}

export type Lists = readonly Pick<ShownSet, "key" | "ids">[];

/** Where a row stands. */
export function placeIn(lists: Lists, set: GroupKey, id: PageId): RowPlace | null {
  const at = lists.find(({ key }) => key === set)?.ids.indexOf(id) ?? -1;
  return at < 0 ? null : { set, at };
}

/** The same place, said by the row above it. The row itself is not counted among the others. */
export function spotAt(lists: Lists, { set, at }: RowPlace, id: PageId): Spot {
  const others = lists.find(({ key }) => key === set)?.ids.filter((one) => one !== id) ?? [];
  const after = others[at - 1];
  return after === undefined ? "start" : { after };
}

const isSameSpot = (one: Spot, other: Spot): boolean =>
  typeof one === "object" && typeof other === "object" ? one.after === other.after : one === other;

/** Whether a row stands there already. */
export function standsAt(
  lists: readonly Pick<ShownSet, "key" | "ids" | "missing" | "tail">[],
  set: GroupKey,
  id: PageId,
  spot: Spot,
): boolean {
  const list = lists.find(({ key }) => key === set);
  const place = placeIn(lists, set, id);
  if (list === undefined || place === null) return false;
  if (spot === "end") {
    return list.missing === 0 && list.tail.length === 0 && list.ids.at(-1) === id;
  }
  return isSameSpot(spotAt(lists, place, id), spot);
}

/** How rows would stand that go to one place of their list together, one behind the other. */
export interface Together {
  /** Whether any of them, or of the others, stands elsewhere then. */
  isMoved: boolean;
  /** How many rows are above them. `null`: they are the last ones, below rows that nobody has read. */
  above: number | null;
}

export function togetherAt(
  lists: readonly Pick<ShownSet, "key" | "ids" | "missing" | "tail">[],
  set: GroupKey,
  rows: readonly PageId[],
  spot: Spot,
): Together {
  const list = lists.find(({ key }) => key === set);
  const ids = list?.ids ?? [];
  const isUnread = list !== undefined && list.missing > 0;
  // Nothing says where among the others they are that stand there already.
  if (spot === "end" && isUnread) return { isMoved: true, above: null };
  const was = [...ids, ...(list?.tail ?? [])];
  const others = was.filter((id) => !rows.includes(id));
  const above =
    spot === "start" ? 0 : spot === "end" ? others.length : others.indexOf(spot.after) + 1;
  const now = others.toSpliced(above, 0, ...rows);
  return { isMoved: now.some((id, at) => was[at] !== id), above };
}
