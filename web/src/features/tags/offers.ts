import { limits } from "@/api/limits";
import type { BlockColor, Tag, TagId } from "@/api/types";

import { colorFor, folded, nameOf, sameName, tooLong } from "./names";

/** One thing the picker offers: a tag that is there, or one to make under the name that was typed. */
export type Offer = { kind: "tag"; tag: Tag } | { kind: "new"; name: string; color: BlockColor };

/** What the person may do with tags: make new ones, or only choose among those they see. */
export type May = "make" | "choose";

export interface Offering {
  /** What was typed so far. */
  typed: string;
  /** The tags the person knows, by name. */
  tags: readonly Tag[];
  /** Those that are chosen already, and so not offered again. */
  taken: readonly TagId[];
  may: May;
}

export interface Offers {
  offers: Offer[];
  /** A sentence below the offers: why something is not among them. */
  note: string | null;
}

/** What tells one offer from the others while the list changes under it. */
export const offerKey = (offer: Offer): string => (offer.kind === "tag" ? offer.tag.id : "new");

/** As many as are drawn at a time. Typing narrows them down. */
const MOST = 50;

/** A name as it is searched: without case and without accents. */
const plain = (name: string): string =>
  folded(name)
    .normalize("NFD")
    .replace(/\p{M}+/gu, "");

/** How well a name fits what was typed: lower is better, `null` is not at all. */
function fit(name: string, wanted: string): number | null {
  const at = plain(name).indexOf(wanted);
  if (at < 0) return null;
  return at === 0 ? 0 : 1;
}

function matching(tags: readonly Tag[], wanted: string): Tag[] {
  return tags
    .flatMap((tag) => {
      const rank = fit(tag.name, wanted);
      return rank === null ? [] : [{ tag, rank }];
    })
    .sort((one, other) => one.rank - other.rank)
    .map(({ tag }) => tag);
}

function cut(tags: readonly Tag[]): Offers {
  const more = tags.length - MOST;
  return {
    offers: tags.slice(0, MOST).map((tag) => ({ kind: "tag", tag })),
    note: more > 0 ? `${more} more. Type to find them.` : null,
  };
}

const NO_NEW = "As a guest you can add the tags you see, but not make new ones.";

/** Why nothing is made under `name`, or `null` when the person may make it. */
function whyNotNew(name: string, may: May): string | null {
  if (tooLong(name)) return `The name of a tag has at most ${limits.tag_name_chars} characters.`;
  return may === "choose" ? `No tag is called “${name}”. ${NO_NEW}` : null;
}

/**
 * What to offer for what was typed: the tags that fit, the best first, and after them a new one
 * under exactly that name, unless there is one already or the person may not make any.
 */
export function offersFor({ typed, tags, taken, may }: Offering): Offers {
  const has = new Set(taken);
  const free = tags.filter(({ id }) => !has.has(id));
  const name = nameOf(typed);
  if (name === null) return cut(free);

  const exact = tags.find((tag) => sameName(tag.name, name));
  const fitting = matching(free, plain(name));
  if (exact !== undefined && has.has(exact.id)) {
    // Said, and the others that fit are offered all the same: "sync" is on the page, and
    // "sync engine" is what somebody is typing.
    return { offers: cut(fitting).offers, note: `This page has the tag “${exact.name}” already.` };
  }
  // The one that is meant comes first, whatever else begins with the same letters.
  const found = cut(exact === undefined ? fitting : [exact, ...fitting.filter((t) => t !== exact)]);
  if (exact !== undefined) return found;

  const why = whyNotNew(name, may);
  if (why !== null) return { offers: found.offers, note: found.offers.length === 0 ? why : null };
  return {
    offers: [...found.offers, { kind: "new", name, color: colorFor(name) }],
    note: found.note,
  };
}
