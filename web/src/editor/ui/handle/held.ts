import type { Editor } from "@tiptap/core";

import { blockWithId } from "../steps";
import { createStore, type Store } from "../store";

/**
 * The block the handle stands at, and whether its menu is open. The block is known by its id: while
 * the menu is open others go on editing, and the block's number in the list changes.
 */
export interface Held {
  id: string;
  menu: boolean;
}

/** Where dragged blocks would land: above the block at `before`, at that depth. */
export interface DropPlace {
  before: number;
  indent: number;
}

/** The blocks that are being dragged, from the top, by their ids. Each takes its children along. */
export interface Dragged {
  ids: readonly string[];
}

/** What the handle of one editor shows. Nothing of it is in the document. */
export interface HandleState {
  held: Store<Held | null>;
  drop: Store<DropPlace | null>;
  dragged: Store<Dragged | null>;
}

/** What the browser is told is dragged. It holds nothing: the blocks never leave their editor. */
export const CARRIED = "application/x-zettel-blocks";

/**
 * Whether what is dropped was taken by a grip. The drop itself says so, and nothing has to be
 * remembered for it: a drag whose end nobody heard must never keep later drops from the text.
 */
export const isBlockDrag = (event: DragEvent): boolean =>
  event.dataTransfer?.types.includes(CARRIED) === true;

export const createHandleState = (): HandleState => ({
  held: createStore<Held | null>(null),
  drop: createStore<DropPlace | null>(null),
  dragged: createStore<Dragged | null>(null),
});

/** The element of the block with that id, wherever the block is by now. */
export function blockElement(editor: Editor, id: string): HTMLElement | null {
  const block = blockWithId(editor, id);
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
