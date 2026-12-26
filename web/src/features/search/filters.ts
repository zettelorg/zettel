import type { DateRange, PageId, SearchFilter, SpaceId, TagId, UserId } from "@/api/types";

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

/** `chosen` with `more`, each filter once, in the order they were chosen. */
export function withChips(chosen: readonly Chip[], more: readonly Chip[]): readonly Chip[] {
  const fresh = more.filter(
    (chip, at) =>
      !chosen.some(({ key }) => key === chip.key) &&
      more.findIndex(({ key }) => key === chip.key) === at,
  );
  return fresh.length === 0 ? chosen : [...chosen, ...fresh];
}
