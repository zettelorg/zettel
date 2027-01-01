/** One thing that can be chosen: an option, a tag, a person, a page. */
export interface Item {
  id: string;
  name: string;
}

export type Offer<Thing extends Item> =
  | { is: "item"; item: Thing; chosen: boolean }
  /** Nothing has the name that was typed, and one can be made. */
  | { is: "new"; name: string };

/** As many as are drawn at a time. Typing narrows them down. */
const MOST = 60;

const plain = (name: string): string =>
  name
    .normalize("NFD")
    .replace(/\p{M}+/gu, "")
    .trim()
    .toLowerCase();

/**
 * What to offer for what was typed: whatever has the words in its name, those that begin with them first. Without words
 * it is everything, in its own order. Last comes a new one, unless something has that very name.
 */
export function offersOf<Thing extends Item>(
  typed: string,
  items: readonly Thing[],
  chosen: readonly string[],
  mayMake: boolean,
): Offer<Thing>[] {
  const wanted = plain(typed);
  const rank = ({ name }: Thing) => plain(name).indexOf(wanted);
  const found = items.filter((item) => rank(item) >= 0);
  if (wanted !== "") found.sort((a, b) => Number(rank(a) > 0) - Number(rank(b) > 0));
  const isThere = items.some(({ name }) => plain(name) === wanted);
  return [
    ...found
      .slice(0, MOST)
      .map((item) => ({ is: "item", item, chosen: chosen.includes(item.id) }) as const),
    ...(mayMake && wanted !== "" && !isThere ? [{ is: "new", name: typed.trim() } as const] : []),
  ];
}

export const offerId = <Thing extends Item>(offer: Offer<Thing>): string =>
  offer.is === "item" ? offer.item.id : "new";

/** The place next to `at` in a list of so many, around its ends. */
export const nextIn = (at: number, by: 1 | -1, count: number): number =>
  count === 0 ? 0 : (at + by + count) % count;
