import type { Editor } from "@tiptap/core";
import type { Node } from "@tiptap/pm/model";

import type { BlockId } from "@/api/types";

import { createStore, type Store, useStore } from "../../store";
import { setPlaying } from "./playing";

/**
 * What a reader has of a frame of another site. `card`: nothing of that site, only what this server
 * has and words of ours. `shown`: they asked for it. `closed`: it was shown, took the keyboard while
 * the reader was elsewhere on the page, and is a card again that says so.
 */
export type Player = "card" | "shown" | "closed";

/** What a press is for: a block, and the address that its frame has. Another address is asked for anew. */
export interface Pressed {
  readonly block: BlockId;
  readonly frame: string;
}

/**
 * The frames of other sites on one page, as its reader has them. **At most one is shown at a time:**
 * `shown` names one block or none. A frame that gets the keyboard from another frame takes it from no
 * part of the page, and the page is told nothing of it (`guard`), so no second frame of another site
 * ever stands beside the one that the reader is in. Whatever shows or closes one comes by here.
 *
 * **Only a block that is on the page has anything here** (`onPage`): one that comes back is a card.
 */
export interface Players {
  readonly shown: Pressed | null;
  /** The blocks whose frame took the keyboard, each with the address of that frame, until it is asked for again. */
  readonly closed: ReadonlyMap<BlockId, string>;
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
export function onPage(all: Players, isThere: (block: BlockId) => boolean): Players {
  const shown = all.shown !== null && isThere(all.shown.block) ? all.shown : null;
  const closed = new Map([...all.closed].filter(([block]) => isThere(block)));
  return shown === all.shown && closed.size === all.closed.size ? all : { shown, closed };
}

/** What the blocks of a page hold as their ids, read or not: an id that was pressed for is one of them or gone. */
function idsOf(doc: Node): ReadonlySet<unknown> {
  const ids = new Set<unknown>();
  doc.forEach((block) => ids.add(block.attrs["id"]));
  return ids;
}

/** Forgets what was pressed for on a block that has left the page, with every change of the page. */
function follow(editor: Editor, players: Store<Players>): void {
  let seen = editor.state.doc;
  editor.on("transaction", () => {
    const { doc } = editor.state;
    const all = players.get();
    if (doc === seen) return;
    seen = doc;
    if (all.shown === null && all.closed.size === 0) return;
    const ids = idsOf(doc);
    players.set(onPage(all, (block) => ids.has(block)));
  });
}

/**
 * What the reader of each page has asked to see. It is with the editor of the page, which goes when
 * the page is left: nothing of it is in the document, nothing is kept in the browser, and no other
 * page knows of it.
 */
const pages = new WeakMap<Editor, Store<Players>>();

function playersIn(editor: Editor): Store<Players> {
  const known = pages.get(editor);
  if (known !== undefined) return known;
  const players = createStore(NO_PLAYERS);
  pages.set(editor, players);
  players.subscribe(() => setPlaying(editor, players.get().shown?.block ?? null));
  follow(editor, players);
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
 * What this reader has of the frame of this block with this address, and how that changes. A block
 * that has no id yet has none.
 */
export function usePlayer(editor: Editor, at: Pressed | null): [Player, (to: Player) => void] {
  const players = playersIn(editor);
  const all = useStore(players);
  const set = (to: Player) => {
    if (at !== null) players.set(put(players.get(), at, to));
  };
  return [playerOf(all, at), set];
}
