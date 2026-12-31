/**
 * How the lists of the server are read. Every answer that is a list has its `items`, and `next`, which says where it goes
 * on: it is sent back as `after`, as it came, and nobody looks into it. It is `null` on the last part.
 */

/** One part of a list, with whatever else the answer says beside it. */
export interface Part<Item, Cursor> {
  items: Item[];
  next: Cursor | null;
}

/** All of a list that the server always gives as a whole. One that comes in parts does not fit in here: its `next` can say more than `null`. */
export async function itemsOf<Item>(answer: Promise<Part<Item, never>>): Promise<Item[]> {
  return (await answer).items;
}

/** The beginning of a list that comes in parts, as much as one part has: for whoever needs no more of it. */
export async function beginningOf<Item>(answer: Promise<Part<Item, unknown>>): Promise<Item[]> {
  return (await answer).items;
}

/** Asks for the part of a list that follows `after`, or for the first one. Say the type of `after`: it is not found by itself. */
type AskForPart<Item, Cursor> = (after: Cursor | null) => Promise<Part<Item, Cursor>>;

/** The first item that `is` the one, in whichever part of the list it is. No more parts are asked for than that takes. */
export async function findInParts<Item, Cursor>(
  ask: AskForPart<Item, Cursor>,
  is: (item: Item) => boolean,
): Promise<Item | undefined> {
  let after: Cursor | null = null;
  do {
    const part: Part<Item, Cursor> = await ask(after);
    const found = part.items.find(is);
    if (found !== undefined) return found;
    after = part.next;
  } while (after !== null);
  return undefined;
}

/** All of a list, one part after the other: each says where the next one begins. */
export async function allParts<Item, Cursor>(ask: AskForPart<Item, Cursor>): Promise<Item[]> {
  const all: Item[] = [];
  await findInParts(ask, (item) => {
    all.push(item);
    return false;
  });
  return all;
}

/**
 * For `useInfiniteQuery` over a list: where the next part starts, and the parts joined as one list. The hook itself is
 * written out where the list is asked for, because its types cannot be worked out for an id that is not known yet.
 *
 *     useInfiniteQuery({ …, initialPageParam: newest, getNextPageParam: nextPart, select: joined })
 */
export function nextPart<Cursor>(last: Part<unknown, Cursor>): Cursor | null {
  return last.next;
}

export function joined<Item>({ pages }: { pages: readonly { items: Item[] }[] }): Item[] {
  return pages.flatMap((part) => part.items);
}
