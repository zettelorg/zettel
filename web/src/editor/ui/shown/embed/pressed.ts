import type { Editor } from "@tiptap/core";
import { useReducer } from "react";

/**
 * What a reader has of a frame of another site. `card`: nothing of that site, only what this server
 * has and words of ours. `shown`: they asked for it. `closed`: it was shown, took the keyboard while
 * the reader was elsewhere on the page, and is a card again that says so.
 */
export type Player = "card" | "shown" | "closed";

/**
 * What the reader of each page has asked to see, by the block and the address of its frame. It is
 * with the editor of the page, which goes when the page is left: nothing of it is in the document,
 * nothing is kept in the browser, and no other page knows of it.
 */
const players = new WeakMap<Editor, Map<string, Player>>();

function playersIn(editor: Editor): Map<string, Player> {
  const known = players.get(editor) ?? new Map<string, Player>();
  players.set(editor, known);
  return known;
}

/** What this reader has of the frame with this key, and how that changes. */
export function usePlayer(editor: Editor, key: string): [Player, (to: Player) => void] {
  const [, draw] = useReducer((count: number) => count + 1, 0);
  const known = playersIn(editor);
  const set = (to: Player) => {
    known.set(key, to);
    draw();
  };
  return [known.get(key) ?? "card", set];
}
