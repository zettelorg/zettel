import type { PropertyValue } from "@/api/types";
import { holdsSeveral, onto, sameValue } from "@/api/values";

import { randomUuid } from "@/lib/random-uuid";

import type { Change, WhyNot } from "./change";

/**
 * Where a value is that the server is not known to have. **There is no other place for one**: a value that somebody has
 * typed is in a cell here, in one of these ways, until the server has it or the person has given it up.
 */
export type Standing =
  /** It is only in a field that is still open. */
  { is: "typed" } | { is: "sending" } | WhyNot;

export interface Held<Group> {
  /** What the person wants there, and what they saw there when they began. */
  readonly change: Change;
  readonly standing: Standing;
  /** What stands in a field that is open now. */
  readonly typed: string | null;
  /** What went out for this cell without an answer. The server may have any of these. */
  readonly unheard: readonly (PropertyValue | null)[];
  readonly group: Group | null;
}

/** A name for one more value of a cell, beside the one that it has. Only that one is ever on its way. */
export const besideOf = (cell: string): string => `${cell}~${randomUuid()}`;

/** Why a value stays here, or `null` for one that is still on its way to somewhere. */
export const whyIn = (standing: Standing): WhyNot | null =>
  standing.is === "typed" || standing.is === "sending" ? null : standing;

export const fresh = { typed: null, unheard: [], group: null } as const;

/** A change of a cell that has one already which is not stored: both go on as one. */
export function carried({ change: before, standing }: Held<unknown>, change: Change): Change {
  const row = before.row === undefined ? {} : { row: before.row };
  if (standing.is === "sending") {
    // It was shown, so the later one was made of it. But a list can have been opened before the last thing came into the cell:
    // nothing that it does not show is taken away.
    const next = holdsSeveral[change.kind] ? onto(before.next, change) : change.next;
    return { ...change, ...row, base: before.base, next };
  }
  return {
    ...change,
    ...row,
    next: holdsSeveral[change.kind] ? onto(change.next, before) : change.next,
  };
}

/** What a cell with several things has to have, when the server has `now` and may have heard of each earlier try. */
const wantedOf = ({ change, unheard }: Held<unknown>, now: PropertyValue | null) =>
  [change.base, ...unheard].reduce((value, base) => onto(value, { ...change, base }), now);

/** The same value once somebody has looked what became of an earlier try: the server has `now`. `null`: that is the value. */
export function lookedAt<Group>(held: Held<Group>, now: PropertyValue | null): Held<Group> | null {
  const { change, unheard } = held;
  const isSeveral = holdsSeveral[change.kind];
  const next = isSeveral ? wantedOf(held, now) : change.next;
  if (sameValue(now, next)) return null;
  const isOurs = [change.base, ...unheard].some((value) => sameValue(value, now));
  return isOurs || isSeveral
    ? { ...held, change: { ...change, base: now, next }, unheard: [] }
    : { ...held, standing: { is: "taken", theirs: now }, unheard: [] };
}

/** What a change waits for: the others of its page, and for a new row those that were made before it. */
export const turnsOf = ({ page, row }: Change): string[] =>
  row === undefined ? [page] : [page, "new"];

/** The rows of a request, or the cells of its one row. */
export function partsOf(changes: readonly Change[]): Change[][] {
  const pages = [...new Set(changes.map(({ page }) => page))];
  return pages.length === 1
    ? changes.map((change) => [change])
    : pages.map((page) => changes.filter((change) => change.page === page));
}
