import type { GroupKey, PageId, Row, RowsGroup } from "@/api/types";

import type { Rows, RowSet } from "./model";

/** Where a row is put that stands in its place whatever the server says. */
export type Spot = "start" | "end" | { after: PageId };

/**
 * A row that stays where the person has it: the one that they are in, one that they have dragged, one that they are
 * just making. Whatever its values say by now, it goes to its place in the list only when it is let go.
 */
export interface Fixed {
  /** What it is called on the screen. A row that is being made has no other name yet. */
  id: PageId;
  /** Its page, once there is one. */
  page: PageId | null;
  set: GroupKey;
  /** Other lists that it was taken out of and is not to be seen in. */
  goneFrom: readonly GroupKey[];
  /** Where it begins to stand. From then on it keeps its neighbours. */
  spot: Spot;
  row: Row;
  /** The server has not answered yet to its move: it stays here also when the person goes on to another row. */
  isMoving?: boolean;
}

export interface ShownSet {
  key: GroupKey;
  group: RowsGroup | null;
  count: number;
  /** The rows to draw, by what they are called on the screen. */
  ids: readonly PageId[];
  /** How many more there are that have not been read. They are drawn as places. */
  missing: number;
  /** Rows below those. */
  tail: readonly PageId[];
}

/**
 * The place in `ids` at which a row has as many of its old neighbours as possible on the side where they were. So one of
 * them that goes elsewhere does not take the row along. Between places that are equally good the server decides, which has the
 * row before the one at `own`: a row that comes back above it is above it.
 */
export function placeAmong(
  ids: readonly PageId[],
  was: readonly PageId[],
  row: PageId,
  own = 0,
): number {
  const at = was.indexOf(row);
  const before = new Set(was.slice(0, at));
  const after = new Set(was.slice(at + 1));
  let [best, most, sum] = [0, 0, 0];
  for (const [index, id] of ids.entries()) {
    if (before.has(id)) sum += 1;
    else if (after.has(id)) sum -= 1;
    const isNearer = Math.abs(index + 1 - own) < Math.abs(best - own);
    if (sum > most || (sum === most && isNearer)) [best, most] = [index + 1, sum];
  }
  return best;
}

function put(ids: PageId[], { id, spot }: Fixed, was: readonly PageId[], own: number): void {
  if (was.includes(id)) ids.splice(placeAmong(ids, was, id, own), 0, id);
  else if (spot === "start") ids.unshift(id);
  else if (spot === "end") ids.push(id);
  else {
    const above = ids.indexOf(spot.after);
    // The row that it was put behind can be gone by now, and then it stands where the server has it.
    ids.splice(above < 0 ? own : above + 1, 0, id);
  }
}

/** Those that stand below rows which have not been read: whatever was put at the end, and behind one of these. */
function belowUnread(here: readonly Fixed[], missing: number): readonly Fixed[] {
  const below: Fixed[] = [];
  if (missing === 0) return below;
  for (const one of here) {
    const { spot } = one;
    const isBehind = typeof spot === "object" && below.some(({ id }) => id === spot.after);
    if (spot === "end" || isBehind) below.push(one);
  }
  return below;
}

/** What to draw of one list: its rows, with those that stay where the person has them. */
function shownSet(
  set: RowSet,
  fixed: readonly Fixed[],
  was: ShownSet | undefined,
  placed: PageId | null,
): ShownSet {
  const here = fixed.filter((one) => one.set === set.key);
  const hidden = new Set(
    fixed.flatMap(({ set: at, goneFrom, id, page }) =>
      at === set.key || goneFrom.includes(set.key) ? [id, page] : [],
    ),
  );
  const ids = set.order.filter((id) => !hidden.has(id));
  const missing = set.rest.is === "all" ? 0 : Math.max(0, set.count - set.order.length);
  const before = was === undefined ? [] : [...was.ids, ...was.tail];
  const below = belowUnread(here, missing);
  for (const one of here.filter((each) => !below.includes(each))) {
    const own = set.order.slice(0, Math.max(0, set.order.indexOf(one.page ?? one.id)));
    const above = own.filter((id) => !hidden.has(id)).length;
    // What stood below rows that nobody had read stands below them still, now that they are here.
    if (one.id !== placed && was?.tail.includes(one.id) === true) ids.push(one.id);
    else put(ids, one, one.id === placed ? [] : before, above);
  }
  const { key, group, count } = set;
  return { key, group, count, ids, missing, tail: below.map(({ id }) => id) };
}

/** Whether only more rows have been read at the ends of these lists: then nothing that is drawn moves. */
export const isLonger = (was: readonly ShownSet[], now: readonly ShownSet[]): boolean =>
  was.length === now.length &&
  was.some(({ ids }, at) => ids.length < (now[at]?.ids.length ?? 0)) &&
  was.every(({ key, ids, missing, tail }, at) => {
    const next = now[at];
    return (
      next?.key === key &&
      tail.length === 0 &&
      next.tail.length === 0 &&
      ids.every((id, place) => id === next.ids[place]) &&
      ids.length + missing === next.ids.length + next.missing
    );
  });

/** `placed`: the row that the person has just put somewhere, whatever stood beside it before. */
export const shownSets = (
  rows: Rows,
  fixed: readonly Fixed[],
  was: readonly ShownSet[],
  placed: PageId | null = null,
): readonly ShownSet[] =>
  rows.sets.map((set) =>
    shownSet(
      set,
      fixed,
      was.find(({ key }) => key === set.key),
      placed,
    ),
  );
