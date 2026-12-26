import type { PageId, PageNode, Timestamp } from "@/api/types";

import { isOffer, type Action, type ActionKey } from "./actions";

/**
 * The list of the switcher: named groups, always in this order. One more kind of result is one
 * more group here, and nothing else changes.
 */
export const groupIds = ["recent", "favourites", "pages", "actions"] as const;
export type GroupId = (typeof groupIds)[number];

export const groupLabels = {
  recent: "Recent",
  favourites: "Favourites",
  pages: "Pages",
  actions: "Actions",
} as const satisfies Record<GroupId, string>;

/** A page that goes into the list, with what its row shows besides the page. */
export interface Found {
  page: PageNode;
  /** What to mark in the title: a start and an end, then the next pair. */
  marks: readonly number[];
  /** Where the page is, outermost first: its space, then the pages above it. */
  path: readonly string[];
  /** When the person last opened it, for a row that says so. */
  visited: Timestamp | null;
}

export interface PageRow extends Found {
  kind: "page";
  group: Exclude<GroupId, "actions">;
  /** The page's id: a row is its page, wherever in the list it stands. */
  key: PageId;
}

export interface ActionRow {
  kind: "action";
  group: "actions";
  key: `action:${ActionKey}`;
  action: Action;
}

export type Row = PageRow | ActionRow;

export interface Groups {
  recent: readonly Found[];
  favourites: readonly Found[];
  pages: readonly Found[];
  actions: readonly Action[];
}

const pageGroups = ["recent", "favourites", "pages"] as const;

/**
 * Every row of the list, top to bottom. A page is listed once, in the first group that has it,
 * and inside a group the order is the one given: whoever found the pages ordered them.
 */
export function switcherRows(groups: Groups): Row[] {
  const rows: Row[] = [];
  const listed = new Set<string>();
  for (const group of pageGroups) {
    for (const found of groups[group]) {
      if (listed.has(found.page.id)) continue;
      listed.add(found.page.id);
      rows.push({ kind: "page", group, key: found.page.id, ...found });
    }
  }
  for (const action of groups.actions) {
    const key = `action:${action.id}` as const;
    if (listed.has(key)) continue;
    listed.add(key);
    rows.push({ kind: "action", group: "actions", key, action });
  }
  return rows;
}

/** The rows under their headings: each group that has rows, in order. */
export function groupsOf<Each extends { group: GroupId }>(rows: readonly Each[]) {
  return groupIds
    .map((id) => ({ id, label: groupLabels[id], rows: rows.filter((row) => row.group === id) }))
    .filter((group) => group.rows.length > 0);
}

/**
 * The rows without the pages the reader can no longer open. It is asked every time the list is
 * drawn, so a page that was taken away is gone from it at once, whatever state the list is in.
 */
export function withoutGone(rows: readonly Row[], has: (id: PageId) => boolean): readonly Row[] {
  const left = rows.filter((row) => row.kind === "action" || has(row.key));
  return left.length === rows.length ? rows : left;
}

const counted = (count: number, one: string) => `${count} ${one}${count === 1 ? "" : "s"}`;

/** A row that offers to make a page of what was typed. It is no find, and Enter never opens it by itself. */
export const offered = (row: Row) => row.kind === "action" && isOffer(row.action.id);

/**
 * "4 pages, 1 action": what a screen reader is told about the rows. An entry that makes a page of
 * the text is no find, and is not counted.
 */
export function described(rows: readonly Row[]): string {
  const pages = rows.filter((row) => row.kind === "page").length;
  const actions = rows.filter((row) => row.kind === "action" && !offered(row)).length;
  const parts = [
    ...(pages > 0 ? [counted(pages, "page")] : []),
    ...(actions > 0 ? [counted(actions, "action")] : []),
  ];
  return parts.join(", ");
}
