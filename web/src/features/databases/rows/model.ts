import type { GroupKey, PageId, Row, RowList, RowPlace, RowsGroup } from "@/api/types";

/**
 * The rows of a view as far as they are known: one list, or one for each group. Everything here is plain data and
 * plain sums. What is asked when is in `store.ts`.
 */

/** The key of the one list of rows that are in no groups. No group has it. */
export const ALL: GroupKey = "";

/** Whether the server has more of a list. `after` is where it goes on, or `null` for a list of which nothing came. */
export type Rest = { is: "all" } | { is: "more"; after: RowPlace | null };

export interface RowSet {
  key: GroupKey;
  /** What the group is, for rows that are in groups. */
  group: RowsGroup | null;
  /** How many rows it has on the server. */
  count: number;
  /** The rows that are here, from the first one on, without a gap. */
  order: readonly PageId[];
  rest: Rest;
}

export interface Rows {
  sets: readonly RowSet[];
  /** Every row that is in one of them. */
  byId: ReadonlyMap<PageId, Row>;
  /** How many rows the view has in all. A row with two people is in two groups, and counts once. */
  count: number;
}

const restOf = (next: RowPlace | null): Rest =>
  next === null ? { is: "all" } : { is: "more", after: next };

const groupOf = ({ group }: Row): GroupKey => group ?? ALL;

function idsByGroup(items: readonly Row[]): ReadonlyMap<GroupKey, PageId[]> {
  const ids = new Map<GroupKey, PageId[]>();
  for (const row of items) {
    const those = ids.get(groupOf(row)) ?? [];
    those.push(row.id);
    ids.set(groupOf(row), those);
  }
  return ids;
}

/** What the first answer has: the beginning of the list, or of each group. */
export function firstRows({ items, groups, count, next }: RowList): Rows {
  const ids = idsByGroup(items);
  const byId = new Map(items.map((row) => [row.id, row]));
  if (groups === undefined) {
    const order = items.map(({ id }) => id);
    return { sets: [{ key: ALL, group: null, count, order, rest: restOf(next) }], byId, count };
  }
  const sets = groups.map((group): RowSet => {
    const order = ids.get(group.group) ?? [];
    // Of the groups after the first forty nothing comes, and nothing says where they go on.
    const rest: Rest =
      order.length < group.count ? { is: "more", after: group.next } : { is: "all" };
    return { key: group.group, group, count: group.count, order, rest };
  });
  return { sets, byId, count };
}

/** Only the rows that are still in a set. */
function kept(sets: readonly RowSet[], byId: ReadonlyMap<PageId, Row>): ReadonlyMap<PageId, Row> {
  const used = new Set(sets.flatMap(({ order }) => order));
  return new Map([...byId].filter(([id]) => used.has(id)));
}

const withRows = (byId: ReadonlyMap<PageId, Row>, items: readonly Row[]) =>
  new Map([...byId, ...items.map((row) => [row.id, row] as const)]);

/**
 * The next part of one set. A row that is here already has come from further down in the meantime: it is in
 * the place that the server says now, and not in both.
 */
export function withPart(rows: Rows, key: GroupKey, part: RowList): Rows {
  const come = new Set(part.items.map(({ id }) => id));
  const sets = rows.sets.map((set) =>
    set.key === key
      ? {
          ...set,
          count: part.count,
          order: [...set.order.filter((id) => !come.has(id)), ...come],
          rest: restOf(part.next),
        }
      : set,
  );
  return {
    sets,
    byId: withRows(rows.byId, part.items),
    count: key === ALL ? part.count : rows.count,
  };
}

/** The last row of a set that goes on: whatever comes after it comes with the next part. */
const lastOf = ({ order, rest }: RowSet): PageId | undefined =>
  rest.is === "more" ? order.at(-1) : undefined;

/**
 * Which rows to ask about when some have changed: those, and the last row of each set that goes on. What the answer lists
 * after that one is not here yet, and must not be: it comes with the next part.
 */
export const asksAbout = (rows: Rows, changed: Iterable<PageId>): PageId[] => [
  ...new Set([...changed, ...rows.sets.flatMap((set) => lastOf(set) ?? [])]),
];

export interface Patched {
  rows: Rows;
  /** Rows to ask about once more, with the ones that they stand after: nobody has told of those yet. */
  again: ReadonlySet<PageId>;
  /** Sets that have to be read anew: where they go on is no longer known, or something was missed. */
  reload: ReadonlySet<GroupKey>;
}

interface Placed {
  order: PageId[];
  again: PageId[];
  /** Whether the last row of a set that goes on is where it was. */
  isWhole: boolean;
}

/** Puts the rows that an answer lists for a set into their places. They are in the order of the list. */
function place(set: RowSet, changed: ReadonlySet<PageId>, items: readonly Row[]): Placed {
  const last = lastOf(set);
  const order = set.order.filter((id) => !changed.has(id));
  const again: PageId[] = [];
  // Nothing of it is here: whatever is in it comes with its first part.
  if (set.rest.is === "more" && last === undefined) return { order, again, isWhole: true };
  for (const { id, after_page_id: before } of items) {
    if (id === last) return { order, again, isWhole: !changed.has(id) };
    const at = before === undefined ? 0 : order.indexOf(before) + 1;
    if (before !== undefined && at === 0) again.push(id, before);
    else order.splice(at, 0, id);
  }
  return { order, again, isWhole: last === undefined };
}

/** The sets that the answer names, in its order: a group can be new, or gone with its option. */
function setsNow(rows: Rows, groups: readonly RowsGroup[] | undefined, count: number): RowSet[] {
  if (groups === undefined) return rows.sets.map((set) => ({ ...set, count }));
  const known = new Map(rows.sets.map((set) => [set.key, set]));
  return groups.map((group) => {
    const set = known.get(group.group);
    const rest: Rest = set?.rest ?? { is: "all" };
    return { key: group.group, group, count: group.count, order: set?.order ?? [], rest };
  });
}

/**
 * The rows after somebody has changed some of them. `answer` is that to `asksAbout`: where these rows stand now, among
 * all. Whatever else is here keeps its order, because nobody has touched it.
 */
export function patched(rows: Rows, changed: ReadonlySet<PageId>, answer: RowList): Patched {
  const again = new Set<PageId>();
  const reload = new Set<GroupKey>();
  const sets = setsNow(rows, answer.groups, answer.count).map((set) => {
    const items = answer.items.filter((row) => groupOf(row) === set.key);
    const placed = place(set, changed, items);
    for (const id of placed.again) again.add(id);
    const isShort = set.rest.is === "all" && placed.order.length !== set.count;
    if (!placed.isWhole || (isShort && placed.again.length === 0)) reload.add(set.key);
    return { ...set, order: placed.order };
  });
  const byId = kept(sets, withRows(rows.byId, answer.items));
  return { rows: { sets, byId, count: answer.count }, again, reload };
}

/** The rows with other values or another title, where they stand: before anybody has said where they go. */
export function withRow(rows: Rows, id: PageId, change: (row: Row) => Row): Rows {
  const row = rows.byId.get(id);
  if (row === undefined) return rows;
  return { ...rows, byId: new Map(rows.byId).set(id, change(row)) };
}
