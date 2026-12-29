import type { Editor } from "@tiptap/core";

import { createStore, type Store, useStore } from "../../store";

/**
 * What a reader has of a frame of another site. `card`: nothing of that site, only what this server
 * has and words of ours. `shown`: they asked for it. `closed`: it was shown, took the keyboard while
 * the reader was elsewhere on the page, and is a card again that says so.
 */
export type Player = "card" | "shown" | "closed";

/**
 * The frames of other sites on one page, as its reader has them. **At most one is shown at a time:**
 * `shown` names one block or none. A frame that gets the keyboard from another frame takes it from no
 * part of the page, and the page is told nothing of it (`guard`), so no second frame of another site
 * ever stands beside the one that the reader is in. Whatever shows or closes one comes by here.
 */
export interface Players {
  readonly shown: string | null;
  /** Those that took the keyboard, each until it is asked for again. */
  readonly closed: ReadonlySet<string>;
}

export const NO_PLAYERS: Players = { shown: null, closed: new Set() };

/** A block without an id of its own is none that could be told from another: it is a card. */
export function playerOf(all: Players, key: string | null): Player {
  if (key === null) return "card";
  if (all.shown === key) return "shown";
  return all.closed.has(key) ? "closed" : "card";
}

/** One that is `shown` takes the place of whichever was, which is a card again as if never asked for. */
export function put(all: Players, key: string, to: Player): Players {
  const closed = new Set(all.closed);
  if (to === "closed") closed.add(key);
  else closed.delete(key);
  if (to === "shown") return { shown: key, closed };
  return { shown: all.shown === key ? null : all.shown, closed };
}

/** None is shown any more. */
export const madeWay = (all: Players): Players =>
  all.shown === null ? all : { ...all, shown: null };

/**
 * What the reader of each page has asked to see. It is with the editor of the page, which goes when
 * the page is left: nothing of it is in the document, nothing is kept in the browser, and no other
 * page knows of it.
 */
const pages = new WeakMap<Editor, Store<Players>>();

function playersIn(editor: Editor): Store<Players> {
  const players = pages.get(editor) ?? createStore(NO_PLAYERS);
  pages.set(editor, players);
  return players;
}

/**
 * The reader lets the keyboard into a frame of ours, which shows what somebody wrote. Whichever
 * frame of another site the page shows is a card again: none that runs a script is beside what they
 * type.
 */
export function makeWay(editor: Editor): void {
  const players = playersIn(editor);
  players.set(madeWay(players.get()));
}

/**
 * What this reader has of the frame with this key, and how that changes. The key is the block and
 * the address of its frame; a block that has no id yet has none.
 */
export function usePlayer(editor: Editor, key: string | null): [Player, (to: Player) => void] {
  const players = playersIn(editor);
  const all = useStore(players);
  const set = (to: Player) => {
    if (key !== null) players.set(put(players.get(), key, to));
  };
  return [playerOf(all, key), set];
}
