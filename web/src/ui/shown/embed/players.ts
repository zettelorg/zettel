/**
 * What a reader has of a frame of another site. `card`: nothing of that site, only what this server
 * has and words of ours. `shown`: they asked for it. `closed`: it was shown, took the keyboard while
 * the reader was elsewhere on the page, and is a card again that says so.
 */
export type Player = "card" | "shown" | "closed";

/** What a press is for: a block, by what tells it from the others of its page, and the address that its frame has. Another address is asked for anew. */
export interface Pressed {
  readonly block: string;
  readonly frame: string;
}

/**
 * The frames of other sites on one page, as its reader has them. **At most one is shown at a time:**
 * `shown` names one block or none. A frame that gets the keyboard from another frame takes it from no
 * part of the page, and the page is told nothing of it (`guard.ts`), so no second frame of another site
 * ever stands beside the one that the reader is in. Whatever shows or closes one comes by here.
 *
 * **Only a block that is on the page has anything here** (`onPage`): one that comes back is a card.
 */
export interface Players {
  readonly shown: Pressed | null;
  /** The blocks whose frame took the keyboard, each with the address of that frame, until it is asked for again. */
  readonly closed: ReadonlyMap<string, string>;
}

export const NO_PLAYERS: Players = { shown: null, closed: new Map() };

const isShown = ({ shown }: Players, at: Pressed) =>
  shown !== null && shown.block === at.block && shown.frame === at.frame;

/** A block without an id of its own is none that could be told from another: it is a card. */
export function playerOf(all: Players, at: Pressed | null): Player {
  if (at === null) return "card";
  if (isShown(all, at)) return "shown";
  return all.closed.get(at.block) === at.frame ? "closed" : "card";
}

/** One that is `shown` takes the place of whichever was, which is a card again as if never asked for. */
export function put(all: Players, at: Pressed, to: Player): Players {
  const closed = new Map(all.closed);
  if (to === "closed") closed.set(at.block, at.frame);
  else closed.delete(at.block);
  if (to === "shown") return { shown: at, closed };
  return { shown: isShown(all, at) ? null : all.shown, closed };
}

/** None is shown any more. */
export const madeWay = (all: Players): Players =>
  all.shown === null ? all : { ...all, shown: null };

/**
 * What is left when the page has only these blocks. A press shows a player for as long as its block
 * is on the page: a block that went away, and is written again or comes back with an undo, was not
 * asked for by anybody who looks at it now.
 */
export function onPage(all: Players, isThere: (block: string) => boolean): Players {
  const shown = all.shown !== null && isThere(all.shown.block) ? all.shown : null;
  const closed = new Map([...all.closed].filter(([block]) => isThere(block)));
  return shown === all.shown && closed.size === all.closed.size ? all : { shown, closed };
}
