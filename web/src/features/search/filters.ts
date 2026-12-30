import type { SearchFilter } from "@/api/search";
import type { DateRange, PageId, SpaceId, TagId, UserId } from "@/api/types";

import { rangeLabel } from "./dates";

/**
 * A filter as the switcher holds it: what the server is sent, and what its chip says. The key
 * tells two filters apart, and is the same for the same filter however it was chosen.
 */
export interface Chip {
  key: string;
  filter: SearchFilter;
  label: string;
}

/** Something a filter names, with what it is called on the chip. */
export interface Named<Id> {
  id: Id;
  name: string;
}

/** A filter for each thing somebody can narrow a search by. */
export const chips = {
  below: ({ id, name }: Named<PageId>): Chip => ({
    key: `below:${id}`,
    filter: { filter: "below", page_id: id },
    label: `In ${name}`,
  }),
  space: ({ id, name }: Named<SpaceId>): Chip => ({
    key: `space:${id}`,
    filter: { filter: "space", space_id: id },
    label: `Space: ${name}`,
  }),
  tag: ({ id, name }: Named<TagId>): Chip => ({
    key: `tag:${id}`,
    filter: { filter: "tag", tag_id: id },
    label: `Tag: ${name}`,
  }),
  by: ({ id, name }: Named<UserId>): Chip => ({
    key: `by:${id}`,
    filter: { filter: "created_by", user_id: id },
    label: `By ${name}`,
  }),
  edited: (within: DateRange): Chip => ({
    key: `edited:${rangeLabel(within)}`,
    filter: { filter: "edited", within },
    label: `Edited ${rangeLabel(within)}`,
  }),
  created: (within: DateRange): Chip => ({
    key: `created:${rangeLabel(within)}`,
    filter: { filter: "created", within },
    label: `Created ${rangeLabel(within)}`,
  }),
  titleOnly: (): Chip => ({
    key: "title",
    filter: { filter: "title_only" },
    label: "Titles only",
  }),
} as const;

/** Of these there is one of each kind: a search has one span of days in which a page was edited, or made. */
const isSpan = ({ filter }: Chip) => filter.filter === "edited" || filter.filter === "created";

/**
 * `chosen` with `more`, each filter once, in the order they were chosen. Days that are chosen after others take their
 * place.
 */
export function withChips(chosen: readonly Chip[], more: readonly Chip[]): readonly Chip[] {
  const fresh = more.filter(
    (chip, at) =>
      !chosen.some(({ key }) => key === chip.key) &&
      more.findIndex(({ key }) => key === chip.key) === at,
  );
  if (fresh.length === 0) return chosen;
  const all = [...chosen, ...fresh];
  const isReplaced = (chip: Chip, at: number) =>
    isSpan(chip) && all.slice(at + 1).some(({ filter }) => filter.filter === chip.filter.filter);
  return all.filter((chip, at) => !isReplaced(chip, at));
}

/**
 * What a written name means among the things it could name:
 * - `one`: exactly this, by its whole name, or by a part of it that nothing else has;
 * - `none`: nothing is called so;
 * - `several`: more than one has this in its name, and none is called exactly so;
 * - `loading`: the list it would be in is still on its way;
 * - `unavailable`: that list could not be had.
 */
export type Match<Id> =
  /** `whole`: by its whole name, and not by a part of it. */
  | { found: "one"; named: Named<Id>; whole: boolean }
  | { found: "none" | "several" | "loading" | "unavailable" };

/** Whether the list of things of one kind is there. */
export type ListState = "ready" | "loading" | "unavailable";

/** The match for `typed` among `all`, each with a name: the whole name first, then a part of one. */
export function matchAmong<Id>(all: readonly Named<Id>[], typed: string): Match<Id> {
  const wanted = typed.toLocaleLowerCase();
  if (wanted === "") return { found: "none" };
  const exact = all.find(({ name }) => name.toLocaleLowerCase() === wanted);
  if (exact !== undefined) return { found: "one", named: exact, whole: true };
  const [first, second] = all.filter(({ name }) => name.toLocaleLowerCase().includes(wanted));
  if (first === undefined) return { found: "none" };
  return second === undefined ? { found: "one", named: first, whole: false } : { found: "several" };
}
