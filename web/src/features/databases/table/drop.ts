import type { GroupKey, PageId } from "@/api/types";

import type { ShownSet, Spot } from "../rows/shown";
import type { Line } from "./lines";

/** Where a row would be put that is let go now. */
export interface Landing {
  set: GroupKey;
  spot: Spot;
  /** Which line shows it, and where on that line. */
  mark: { key: string; edge: "above" | "below" | "into" };
}

export interface Dragged {
  id: PageId;
  from: GroupKey;
  /** All rows that go along, that one among them. They stand one below the other. */
  all: readonly PageId[];
}

export interface Around {
  sets: readonly ShownSet[];
  /** Whether people give the rows their order by hand. */
  isOrdered: boolean;
}

/** Beside a row: after the one above it, or after it itself. */
function beside(
  { set, id, key }: Extract<Line, { is: "row" }>,
  half: "above" | "below",
  { all }: Dragged,
  sets: readonly ShownSet[],
): Landing {
  const mark = { key, edge: half };
  const { ids = [], tail = [] } = sets.find((one) => one.key === set) ?? {};
  // Rows below those that have not been read: nobody knows what stands above them.
  if (tail.includes(id)) return { set, spot: "end", mark };
  // Over one that goes along they stay where they are.
  const isOwn = all.includes(id);
  const others = isOwn ? ids : ids.filter((one) => !all.includes(one));
  const first = isOwn ? (all[0] ?? id) : id;
  const after = others[others.indexOf(first) - (half === "below" && !isOwn ? 0 : 1)];
  return { set, spot: after === undefined ? "start" : { after }, mark };
}

/**
 * Where a row goes that is let go over a line, or `null` where it cannot. `half` is the part of the line that the pointer is on.
 * In an order that something else makes, a row goes into another group as a whole, and its own group has no place for it.
 */
export function landingAt(
  line: Line,
  half: "above" | "below",
  dragged: Dragged,
  { sets, isOrdered }: Around,
): Landing | null {
  const { set } = line;
  if (!isOrdered && set !== dragged.from) {
    return { set, spot: "start", mark: { key: `${set}/group`, edge: "into" } };
  }
  switch (line.is) {
    case "row":
      return beside(line, half, dragged, sets);
    case "group":
      return {
        set,
        spot: "start",
        mark: { key: line.key, edge: line.isFolded ? "into" : "below" },
      };
    case "new":
      return { set, spot: "end", mark: { key: line.key, edge: "above" } };
    // It has not been read: nobody can say which row it would stand beside.
    case "missing":
      return null;
  }
}
