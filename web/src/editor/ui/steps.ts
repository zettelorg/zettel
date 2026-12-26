import type { Editor } from "@tiptap/core";
import type { Command } from "@tiptap/pm/state";
import { yUndoPluginKey } from "@tiptap/y-tiptap";

import { type FlatBlock, idOf, readBlocks } from "../flat/model";

/** Whether this person may change the page. Somebody who may only read sees the same blocks. */
export const canEdit = (editor: Editor): boolean => !editor.isDestroyed && editor.isEditable;

/**
 * The one door for every change that a menu, a button or a key of this folder makes. It does nothing
 * on a page that may only be read, and what `act` changes is one step of the undo history: without
 * that, a change within half a second of the last key would be undone together with what was typed
 * before. Tells whether the page may be changed.
 */
export function asOneStep(editor: Editor, act: () => void): boolean {
  if (!canEdit(editor)) return false;
  const history = yUndoPluginKey.getState(editor.state)?.undoManager;
  history?.stopCapturing();
  act();
  history?.stopCapturing();
  return true;
}

/** Runs a command on the editor as it is now, through the door above. Tells whether it applied. */
export function runAsStep(editor: Editor, command: Command): boolean {
  let applied = false;
  asOneStep(editor, () => {
    applied = command(editor.state, (tr) => editor.view.dispatch(tr), editor.view);
  });
  return applied;
}

/** The block with that id, as it is on the page now, or `null` when it is gone. */
export function blockWithId(editor: Editor, id: string | null): FlatBlock | null {
  if (id === null) return null;
  return readBlocks(editor.state.doc).find(({ node }) => idOf(node) === id) ?? null;
}

/** The id of the block at that place in the list, to remember the block by. */
export function idAt(editor: Editor, index: number): string | null {
  const node = editor.state.doc.maybeChild(index);
  return node ? idOf(node) : null;
}

/**
 * Does something to the block with that id, wherever it is by now: whatever stays open while others
 * edit (a menu, a drag, an upload) remembers its block by id, never by its number in the list.
 * Nothing is done when the block is gone.
 */
export function changeBlock(
  editor: Editor,
  id: string | null,
  make: (block: FlatBlock) => Command,
): boolean {
  const block = blockWithId(editor, id);
  return block !== null && runAsStep(editor, make(block));
}
