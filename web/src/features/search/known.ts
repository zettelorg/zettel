import type { Chip } from "./filters";
import type { Lookup, OpenFilter } from "./shorthand";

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
 * and what to offer for a filter that is being typed.
 */
export interface Known {
  lookup: Lookup;
  choices: (open: OpenFilter) => readonly Choice[];
}

/** For a switcher that knows nothing yet: no name means anything, and nothing is offered. */
export const nothingKnown: Known = {
  lookup: { page: () => null, space: () => null, tag: () => null, person: () => null },
  choices: () => [],
};
