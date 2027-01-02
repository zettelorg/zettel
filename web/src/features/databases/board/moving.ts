import type { GroupKey, PageId } from "@/api/types";

import type { Lists, RowPlace } from "../rows/place";
import type { ShownSet } from "../rows/shown";

const step = {
  ArrowUp: [0, -1],
  ArrowDown: [0, 1],
  ArrowLeft: [-1, 0],
  ArrowRight: [1, 0],
} as const;

export type ArrowKey = keyof typeof step;
const arrows = ["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"] as const;
export const arrowOf = (key: string): ArrowKey | undefined => arrows.find((one) => one === key);

/**
 * The next place for a card that goes along with the arrows. `id` is the card itself: it is not counted among those that it
 * goes past. Without an order by hand only the column can be another one.
 */
export function carried(
  columns: Lists,
  { set, at }: RowPlace,
  key: ArrowKey,
  id: PageId,
  isOrdered: boolean,
): RowPlace {
  const [across, down] = step[key];
  const index = columns.findIndex((column) => column.key === set);
  const column = columns[index + across];
  if (column === undefined) return { set, at };
  const room = column.ids.filter((one) => one !== id).length;
  if (!isOrdered) return { set: column.key, at: 0 };
  return { set: column.key, at: Math.min(room, Math.max(0, at + down)) };
}

/** The card beside another one, for the arrows. `columns` are those of which the cards are drawn. */
export function besideCard(
  columns: Lists,
  set: GroupKey,
  id: PageId,
  key: ArrowKey,
): { set: GroupKey; id: PageId } | null {
  const [across, down] = step[key];
  const index = columns.findIndex((column) => column.key === set);
  const at = columns[index]?.ids.indexOf(id) ?? -1;
  if (at < 0) return null;
  if (down !== 0) {
    const next = columns[index]?.ids[at + down];
    return next === undefined ? null : { set, id: next };
  }
  for (let other = index + across; columns[other] !== undefined; other += across) {
    const column = columns[other];
    const next = column?.ids[Math.min(at, column.ids.length - 1)];
    if (column !== undefined && next !== undefined) return { set: column.key, id: next };
  }
  return null;
}

/** The columns as they look while a card is carried: it is drawn where it would go. */
export function withCarried<Column extends Pick<ShownSet, "key" | "ids">>(
  columns: readonly Column[],
  id: PageId,
  from: GroupKey,
  to: RowPlace,
): Column[] {
  return columns.map((column) => {
    if (column.key !== from && column.key !== to.set) return column;
    const ids = column.ids.filter((one) => one !== id);
    if (column.key === to.set) ids.splice(to.at, 0, id);
    return { ...column, ids };
  });
}
