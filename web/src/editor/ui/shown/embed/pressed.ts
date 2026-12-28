import type { Editor } from "@tiptap/core";
import { useReducer } from "react";

/**
 * What the reader of each page has asked to see, by the block and the address of its frame. It is
 * with the editor of the page, which goes when the page is left: nothing of it is in the document,
 * nothing is kept in the browser, and no other page knows of it.
 */
const pressed = new WeakMap<Editor, Set<string>>();

function pressedIn(editor: Editor): Set<string> {
  const known = pressed.get(editor) ?? new Set<string>();
  pressed.set(editor, known);
  return known;
}

/** Whether this reader has asked to see it, and how they say so or take it back. */
export function usePressed(editor: Editor, key: string): [boolean, (is: boolean) => void] {
  const [, draw] = useReducer((count: number) => count + 1, 0);
  const known = pressedIn(editor);
  const set = (is: boolean) => {
    if (is) known.add(key);
    else known.delete(key);
    draw();
  };
  return [known.has(key), set];
}
