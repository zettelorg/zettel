import type { PageId, PageNode, SearchHit, Timestamp } from "@/api/types";
import type { Chip, PickerKind } from "@/features/search";

import { isOffer, type Action, type ActionKey } from "./actions";

/**
 * The list of the switcher: named groups, always in this order. One more kind of result is one
 * more group here, and nothing else changes.
 *
 * Pages come first, in one list, whether this browser found them by their title or the server by
 * anything else, and what can be done comes below them. Whatever arrives late is only ever put
 * below what is there: no row moves under a hand or a key.
 */
export const groupIds = [
  "recent",
  "favourites",
  "pages",
  "results",
  "similar",
  "actions",
  "late",
  "near",
  "pick_in",
  "pick_space",
  "pick_tag",
  "pick_by",
  "pick_edited",
  "pick_created",
] as const;
export type GroupId = (typeof groupIds)[number];

export const groupLabels = {
  recent: "Recent",
  favourites: "Favourites",
  pages: "Pages",
  actions: "Actions",
  // Titles in which a word is missing or was taken for another: below everything that is sure.
  similar: "Similar titles",
  // With filters the server lists everything, whether it found a title or the text.
  results: "Results",
  // What the server found after everything else was on screen.
  late: "More pages",
  // They mean what was typed, and may have none of the words.
  near: "Similar pages",
  pick_in: "Look inside",
  pick_space: "Spaces",
  pick_tag: "Tags",
  pick_by: "Made by",
  pick_edited: "Edited",
  pick_created: "Created",
} as const satisfies Record<GroupId, string>;

/** A page that goes into the list, with what its row shows besides the page. */
export interface Found {
  page: PageNode;
  /** What to mark in the title: a start and an end, then the next pair. */
  marks: readonly number[];
  /** Another name of the page, when that is what was found, with what to mark in it. */
  also: { name: string; marks: readonly number[] } | null;
  /** Where the page is, outermost first: its space, then the pages above it. */
  path: readonly string[];
  /** When the person last opened it, for a row that says so. */
  visited: Timestamp | null;
}

/** Where a page that this browser knows stands in the list. */
type PagePlace =
  | { group: "recent" | "favourites" | "pages" }
  /**
   * Its title only resembles what was typed. `best`: the server has nothing with all of it, or
   * could not be asked, so this is the best there is and Enter may open it by itself.
   */
  | { group: "similar"; best: boolean };

export type PageRow = Found & {
  kind: "page";
  /** The page's id: a row is its page, wherever in the list it stands. */
  key: PageId;
  /** What the server says of it, with a line of its text, once that is there and may be shown. */
  hit?: SearchHit;
} & PagePlace;

/** A page the server found, by its text, its title or another of its names. */
export interface TextRow {
  kind: "text";
  group: "pages" | "results" | "late";
  key: PageId;
  hit: SearchHit;
  /**
   * The row is the answer to an earlier question, and stays until the answer to this one is
   * there. It is shown, and cannot be chosen.
   */
  stale: boolean;
}

/** A page that says in other words what was typed. */
export interface NearRow {
  kind: "near";
  group: "near";
  key: PageId;
  hit: SearchHit;
}

export interface ActionRow {
  kind: "action";
  group: "actions";
  key: `action:${ActionKey}`;
  action: Action;
}

/** One of the things a filter that is being typed can become. */
export interface ChoiceRow {
  kind: "choice";
  group: `pick_${PickerKind}`;
  key: `choice:${string}`;
  chip: Chip;
  label: string;
  hint: string | null;
}

/** Asks for the rows that a group has and does not show. */
export interface MoreRow {
  kind: "more";
  group: "pages" | "results" | "late";
  key: `more:${"pages" | "text"}`;
  label: string;
  /** They are on their way. */
  busy: boolean;
}

export type Row = PageRow | TextRow | NearRow | ActionRow | ChoiceRow | MoreRow;

export interface Groups {
  recent: readonly Found[];
  favourites: readonly Found[];
  pages: readonly Found[];
  actions: readonly Action[];
  /** Pages whose titles only resemble what was typed, and whether they are the best there is. */
  similar?: { pages: readonly Found[]; best: boolean };
}

const pageGroups = ["recent", "favourites", "pages"] as const;

/**
 * The rows of what this browser knows by itself, top to bottom. A page is listed once, in the
 * first group that has it, and inside a group the order is the one given: whoever found the pages
 * ordered them.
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
  for (const found of groups.similar?.pages ?? []) {
    if (listed.has(found.page.id)) continue;
    listed.add(found.page.id);
    const best = groups.similar?.best ?? false;
    rows.push({ kind: "page", group: "similar", key: found.page.id, best, ...found });
  }
  for (const action of groups.actions) {
    const key = `action:${action.id}` as const;
    if (listed.has(key)) continue;
    listed.add(key);
    rows.push({ kind: "action", group: "actions", key, action });
  }
  return rows;
}

/** The rows in the order of their groups, those of each group as they are. */
export const inOrder = (rows: readonly Row[]): readonly Row[] =>
  groupIds.flatMap((id) => rows.filter((row) => row.group === id));

/** The rows under their headings: each group that has rows, in order. */
export function groupsOf<Each extends { group: GroupId }>(rows: readonly Each[]) {
  return groupIds
    .map((id) => ({ id, label: groupLabels[id], rows: rows.filter((row) => row.group === id) }))
    .filter((group) => group.rows.length > 0);
}

/**
 * The rows without the pages the reader can no longer open. It is asked every time the list is
 * drawn, so a page that was taken away is gone from it at once, whatever state the list is in.
 * `has` is asked about the pages this browser found; `gone` holds the pages that left the
 * workspace's tree while the list was open, for those the server found.
 */
export function withoutGone(
  rows: readonly Row[],
  has: (id: PageId) => boolean,
  gone: ReadonlySet<PageId> = new Set(),
): readonly Row[] {
  const left = rows.filter((row) => {
    if (row.kind === "page") return has(row.key);
    return row.kind !== "text" || !gone.has(row.key);
  });
  return left.length === rows.length ? rows : left;
}

/** A row that offers to make a page of what was typed. It is no find, and Enter never opens it by itself. */
export const offered = (row: Row) => row.kind === "action" && isOffer(row.action.id);

const counted = (count: number, one: string) => `${count} ${one}${count === 1 ? "" : "s"}`;

/** The rows of one kind that count as found. */
const kinds = {
  pages: (row: Row) =>
    (row.kind === "page" && row.group !== "similar") ||
    (row.kind === "text" && row.group !== "results" && !row.stale),
  similar: (row: Row) => row.kind === "page" && row.group === "similar",
  near: (row: Row) => row.kind === "near",
  results: (row: Row) => row.kind === "text" && row.group === "results" && !row.stale,
  actions: (row: Row) => row.kind === "action" && !offered(row),
  choices: (row: Row) => row.kind === "choice",
} as const;

/**
 * "4 pages, 2 similar titles, 1 action": what a screen reader is told about the rows. An entry that
 * makes a page of the text is no find, and is not counted, nor is a row of an earlier question.
 */
export function described(rows: readonly Row[]): string {
  const count = (kind: keyof typeof kinds) => rows.filter(kinds[kind]).length;
  const said: [number, string][] = [
    [count("pages"), counted(count("pages"), "page")],
    [count("similar"), counted(count("similar"), "similar title")],
    [count("results"), counted(count("results"), "result")],
    [count("near"), counted(count("near"), "similar page")],
    [count("actions"), counted(count("actions"), "action")],
    [count("choices"), `${count("choices")} to choose from`],
  ];
  return said.flatMap(([number, words]) => (number > 0 ? [words] : [])).join(", ");
}
