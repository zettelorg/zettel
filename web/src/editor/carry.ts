import type { Editor } from "@tiptap/core";
import { TextSelection } from "@tiptap/pm/state";

import type { Key } from "./session/late";

/**
 * What goes from the editor of a document that was given up to the editor of the one after it, so
 * that somebody who is typing notices no more than a caret that jumps: where the caret was, and the
 * keys that were pressed in the text meanwhile.
 */

/** A place in the text: which block of the page, and how far into it. */
interface Place {
  block: number;
  offset: number;
}

export interface Caret {
  anchor: Place;
  head: Place;
}

const WRITES = new Set(["Enter", "Backspace", "Delete"]);
const ONLY_HELD = new Set(["Shift", "Control", "Alt", "Meta", "CapsLock", "AltGraph"]);

/**
 * What a key that was pressed in the text means for the document after this one: a key that writes
 * can be typed again there. `other` is one that cannot, as an arrow or a key of a word that is being
 * composed. `null` is one that does nothing to the text: a key that is only held, and a shortcut,
 * which is the browser's or the app's.
 */
export function readKey(event: KeyboardEvent): Key | "other" | null {
  if (event.ctrlKey || event.metaKey || ONLY_HELD.has(event.key)) return null;
  if (event.isComposing || !(event.key.length === 1 || WRITES.has(event.key))) return "other";
  const { key, code, shiftKey, altKey } = event;
  return { key, code, shiftKey, altKey };
}

function placeOf(editor: Editor, pos: number): Place {
  const $pos = editor.state.doc.resolve(pos);
  if ($pos.depth === 0) return { block: $pos.index(0), offset: 0 };
  return { block: $pos.index(0), offset: pos - $pos.start(1) };
}

/** Where the caret is, or what is marked. */
export function caretOf(editor: Editor): Caret {
  const { anchor, head } = editor.state.selection;
  return { anchor: placeOf(editor, anchor), head: placeOf(editor, head) };
}

/** The position of a place in this document: in the same block, as far in as the block goes. */
function positionOf(editor: Editor, { block, offset }: Place): number | null {
  const { doc } = editor.state;
  if (doc.childCount === 0) return null;
  const index = Math.min(block, doc.childCount - 1);
  let start = 1;
  for (let at = 0; at < index; at += 1) start += doc.child(at).nodeSize;
  // A block that is shorter now, or another one, takes the caret at its end.
  const reach = block === index ? Math.min(offset, doc.child(index).content.size) : 0;
  return start + reach;
}

/** Puts the caret where it was in the document before, as nearly as this one has that place. */
export function putCaret(editor: Editor, caret: Caret): void {
  const anchor = positionOf(editor, caret.anchor);
  const head = positionOf(editor, caret.head);
  if (anchor === null || head === null) return;
  const { doc, tr } = editor.state;
  const $anchor = doc.resolve(Math.min(anchor, doc.content.size));
  const $head = doc.resolve(Math.min(head, doc.content.size));
  const selection = TextSelection.between($anchor, $head);
  editor.view.dispatch(tr.setSelection(selection));
}

/** Types a letter as the editor takes one from the keyboard, with everything that follows from it. */
function typeLetter(editor: Editor, letter: string): void {
  const { view } = editor;
  const { from, to } = view.state.selection;
  const insert = () => view.state.tr.insertText(letter, from, to);
  const taken = view.someProp("handleTextInput", (handle) =>
    handle(view, from, to, letter, insert),
  );
  if (taken !== true) view.dispatch(insert());
}

/** Does what the keys would have done, had there been a document to type into. */
export function replay(editor: Editor, keys: readonly Key[]): void {
  for (const pressed of keys) {
    if (editor.isDestroyed) return;
    if (pressed.key.length === 1 && !pressed.altKey) {
      typeLetter(editor, pressed.key);
      continue;
    }
    // Enter, Backspace, Delete: the editor's own keys, which it reads from the event.
    const event = new KeyboardEvent("keydown", { ...pressed, bubbles: true, cancelable: true });
    editor.view.dom.dispatchEvent(event);
  }
}
