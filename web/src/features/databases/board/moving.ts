import type { GroupKey, PageId } from "@/api/types";

import type { ShownSet, Spot } from "../rows/shown";

/** Where a card is, or would go: in which column, and how many cards are above it. */
export interface CardPlace {
  set: GroupKey;
  at: number;
}

type Columns = readonly Pick<ShownSet, "key" | "ids">[];

/** Where a card stands. */
export function placeIn(columns: Columns, set: GroupKey, id: PageId): CardPlace | null {
  const at = columns.find(({ key }) => key === set)?.ids.indexOf(id) ?? -1;
  return at < 0 ? null : { set, at };
}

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
  columns: Columns,
  { set, at }: CardPlace,
  key: ArrowKey,
  id: PageId,
  isOrdered: boolean,
): CardPlace {
  const [across, down] = step[key];
  const index = columns.findIndex((column) => column.key === set);
  const column = columns[index + across];
  if (column === undefined) return { set, at };
  const room = column.ids.filter((one) => one !== id).length;
  if (!isOrdered) return { set: column.key, at: 0 };
  return { set: column.key, at: Math.min(room, Math.max(0, at + down)) };
}

/** The same place, said by the card above it. */
export function spotAt(columns: Columns, { set, at }: CardPlace, id: PageId): Spot {
  const others = columns.find(({ key }) => key === set)?.ids.filter((one) => one !== id) ?? [];
  const after = others[at - 1];
  return after === undefined ? "start" : { after };
}

/** The columns as they look while a card is carried: it is drawn where it would go. */
export function withCarried<Column extends Pick<ShownSet, "key" | "ids">>(
  columns: readonly Column[],
  id: PageId,
  from: GroupKey,
  to: CardPlace,
): Column[] {
  return columns.map((column) => {
    if (column.key !== from && column.key !== to.set) return column;
    const ids = column.ids.filter((one) => one !== id);
    if (column.key === to.set) ids.splice(to.at, 0, id);
    return { ...column, ids };
  });
}
