import { parseId } from "@/api/boundary";
import { ApiError } from "@/api/errors";
import type { OfGroup, RowSpot } from "@/api/rows";
import type { GroupKey, NamedValue, PageId, RowsGroup } from "@/api/types";
import { holdWork } from "@/editor";
import type { Change } from "@/features/properties";
import { randomUuid } from "@/lib/random-uuid";

import type { Spot } from "./rows/shown";

/** A row cannot have values before there is a page. Whoever wrote them is told so. */
export const notMade = () =>
  new ApiError(409, "the row was not made", {
    code: "bad_request",
    message: "The row itself could not be made. Save its name first.",
    field: null,
    made: null,
  });

export const textOf = (change: Pick<Change, "next">): string =>
  change.next?.kind === "text" ? change.next.text : "";

/** What a row is called on the screen until it has a page. */
export function newId(): PageId {
  const id = parseId("PageId", randomUuid());
  if (id === null) throw new Error("a random UUID is no id");
  return id;
}

export function byPage(changes: readonly Change[]): ReadonlyMap<PageId, readonly Change[]> {
  const pages = new Map<PageId, Change[]>();
  for (const change of changes) {
    const those = pages.get(change.page) ?? [];
    those.push(change);
    pages.set(change.page, those);
  }
  return pages;
}

/** `values` with those that an answer names in their place. */
export function withValues(
  values: readonly NamedValue[],
  said: readonly NamedValue[],
): NamedValue[] {
  const ids = new Set(said.map(({ property_id }) => property_id));
  return [
    ...values.filter(({ property_id }) => !ids.has(property_id)),
    ...said.filter(({ value }) => value !== null),
  ];
}

/** A row is drawn where it was moved to already: whoever closes the tab before the server has answered is asked first. */
export function holdTab(moved: Promise<unknown>, page: PageId, title: string): void {
  const work = `move:${newId()}`;
  holdWork(work, { page, text: title || "Untitled" });
  const end = () => holdWork(work, null);
  moved.then(end, end);
}

/** The most rows that one request changes. */
const TOGETHER = 100;

export const inParts = <One>(all: readonly One[]): One[][] =>
  Array.from({ length: Math.ceil(all.length / TOGETHER) }, (_, at) =>
    all.slice(at * TOGETHER, (at + 1) * TOGETHER),
  );

/** Where a row was dragged. */
export interface MoveTo {
  /** The list in which it is from now on. */
  set: GroupKey;
  /** The group that it goes into, or `null` where it stays in the list that it is in. */
  to: OfGroup | null;
  from: RowsGroup | null;
  spot: Spot;
  /** Whether the order of the list is the one that people give it by hand. */
  isOrdered: boolean;
}

/** Where a row goes, for a request. `after`: the page of the row that it goes behind, if it has one. */
export const spotOf = (spot: Spot, after: PageId | null): RowSpot =>
  after !== null ? { to: "after", row: after } : { to: spot === "start" ? "first" : "last" };

/** A row that is being made. */
export interface Added {
  /** What it is called on the screen meanwhile. */
  id: PageId;
  /** Its page, once there is one. `null`: it could not be made, which is said. */
  made: Promise<PageId | null>;
}

/** The list that a move takes a row out of, if it is another one than the one that it goes to. */
export const leftBy = (from: RowsGroup | null, to: MoveTo["to"]): readonly GroupKey[] =>
  from !== null && from.group !== to?.group.group ? [from.group] : [];
