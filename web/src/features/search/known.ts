import type { DateRange } from "@/api/search";
import type { PageId, SpaceId, TagId, UserId } from "@/api/types";

import type { Chip, ListState, Match } from "./filters";

/** The names that are followed by one of a list: of pages, spaces, tags, people, or days. */
export const pickerKinds = ["in", "space", "tag", "by", "edited", "created"] as const;
export type PickerKind = (typeof pickerKinds)[number];

/** A filter that is being typed: its name, and what was typed after the colon so far. */
export interface OpenFilter {
  kind: PickerKind;
  typed: string;
  /** The piece of the text it is, as it was typed. */
  raw: string;
  /** Where that piece begins in the box. */
  at: number;
}

/** Who and what a name after a colon can mean. */
export interface Lookup {
  page: (title: string) => Match<PageId>;
  space: (name: string) => Match<SpaceId>;
  tag: (name: string) => Match<TagId>;
  person: (name: string) => Match<UserId>;
  /** The days that a word or a date means, or `null` when it means none. */
  days: (text: string) => DateRange | null;
}

/** One of the things a filter that is being typed can become, as a list offers it. */
export interface Choice {
  chip: Chip;
  /** What the row says: the name of the tag, the person, the page, or the days. */
  label: string;
  /** What tells two of the same name apart, such as where a page is. */
  hint: string | null;
}

/**
 * What the filters of a search can name in this workspace: who and what a written name means,
 * what to offer for a filter that is being typed, and whether the list for a kind is there.
 */
export interface Known {
  lookup: Lookup;
  choices: (open: OpenFilter) => readonly Choice[];
  state: (kind: PickerKind) => ListState;
}

const none = () => ({ found: "none" }) as const;

/** For a switcher that knows nothing yet: no name means anything, and nothing is offered. */
export const nothingKnown: Known = {
  lookup: { page: none, space: none, tag: none, person: none, days: () => null },
  choices: () => [],
  state: () => "ready",
};
