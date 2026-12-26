import type { Editor } from "@tiptap/core";

import { readBlocks } from "../../flat/model";
import { createStore, type Store } from "../store";

/** The block the handle stands at, and whether its menu is open. */
export interface Held {
  index: number;
  menu: boolean;
}

/** Where a dragged block would land: above the block at `before`, at that depth. */
export interface DropPlace {
  before: number;
  indent: number;
}

/** What the handle of one editor shows. Nothing of it is in the document. */
export interface HandleState {
  held: Store<Held | null>;
  drop: Store<DropPlace | null>;
  /** The block that is being dragged, or null. */
  dragged: Store<number | null>;
}

export const createHandleState = (): HandleState => ({
  held: createStore<Held | null>(null),
  drop: createStore<DropPlace | null>(null),
  dragged: createStore<number | null>(null),
});

/** The element of the block at `index`. */
export function blockElement(editor: Editor, index: number): HTMLElement | null {
  const block = readBlocks(editor.state.doc)[index];
  const element = block ? editor.view.nodeDOM(block.pos) : null;
  return element instanceof HTMLElement ? element : null;
}

/** The index of the block an element of the page belongs to, or null. */
export function blockIndexOf(editor: Editor, element: Element | null): number | null {
  const { view } = editor;
  let block = element;
  while (block && block.parentElement !== view.dom) block = block.parentElement;
  if (!block) return null;
  const index = [...view.dom.children].indexOf(block);
  return index === -1 ? null : index;
}
