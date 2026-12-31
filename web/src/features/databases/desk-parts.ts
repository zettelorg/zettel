import { parseId } from "@/api/boundary";
import { ApiError } from "@/api/errors";
import type { NamedValue, PageId } from "@/api/types";
import type { Change } from "@/features/properties";
import { randomUuid } from "@/lib/random-uuid";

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

/** The most rows that one request changes. */
const TOGETHER = 100;

export const inParts = <One>(all: readonly One[]): One[][] =>
  Array.from({ length: Math.ceil(all.length / TOGETHER) }, (_, at) =>
    all.slice(at * TOGETHER, (at + 1) * TOGETHER),
  );
