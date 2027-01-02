import type { Editor } from "@tiptap/core";
import type { Node } from "@tiptap/pm/model";

import {
  madeWay,
  NO_PLAYERS,
  onPage,
  type Player,
  type Players,
  playerOf,
  type Pressed,
  put,
} from "@/ui/shown/embed/players";

import { createStore, type Store, useStore } from "../../store";
import { movesAcross } from "./across";
import { setPlaying } from "./playing";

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
  players.subscribe(() => {
    const { shown } = players.get();
    setPlaying(editor, shown && movesAcross(shown.block));
  });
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
