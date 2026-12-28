import type { Editor } from "@tiptap/core";
import type { Command } from "@tiptap/pm/state";
import { yUndoPluginKey } from "@tiptap/y-tiptap";

import type { BlockId } from "@/api/types";

import { type FlatBlock, idOf, readBlocks, subtreeEnd } from "../flat/model";
import type { StepName } from "./stepNames";

export { STEPS, type StepName } from "./stepNames";

/** Whether this person may change the page. Somebody who may only read sees the same blocks. */
export const canEdit = (editor: Editor): boolean => !editor.isDestroyed && editor.isEditable;

/** How many steps are being made in each editor right now. One step can be made of several changes. */
const open = new WeakMap<Editor, number>();

/** Whether a step is being made: what is dispatched meanwhile belongs to it. */
export const isInStep = (editor: Editor): boolean => (open.get(editor) ?? 0) > 0;

/** Ends the entry of the undo history that is being written, so that what comes next is another. */
export function cutHistory(editor: Editor): void {
  yUndoPluginKey.getState(editor.state)?.undoManager.stopCapturing();
}

/**
 * The one door for every change that a menu, a button or a key of this folder makes. It does nothing
 * on a page that may only be read, and what `act` changes is one step of the undo history: without
 * that, a change within half a second of the last key would be undone together with what was typed
 * before. Tells whether the page may be changed.
 */
export function asOneStep(editor: Editor, _step: StepName, act: () => void): boolean {
  if (!canEdit(editor)) return false;
  cutHistory(editor);
  open.set(editor, (open.get(editor) ?? 0) + 1);
  try {
    act();
  } finally {
    open.set(editor, (open.get(editor) ?? 1) - 1);
    cutHistory(editor);
  }
  return true;
}

/** Runs a command on the editor as it is now, through the door above. Tells whether it applied. */
export function runAsStep(editor: Editor, step: StepName, command: Command): boolean {
  let applied = false;
  asOneStep(editor, step, () => {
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
export function idAt(editor: Editor, index: number): BlockId | null {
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
  step: StepName,
  id: string | null,
  make: (block: FlatBlock) => Command,
): boolean {
  const block = blockWithId(editor, id);
  return block !== null && runAsStep(editor, step, make(block));
}

/**
 * The place just below a block and everything under it. A block put right after the block itself
 * would take its children over.
 */
export function belowFamily(blocks: readonly FlatBlock[], block: FlatBlock): number {
  return blocks[subtreeEnd(blocks, block.index) - 1]?.end ?? block.end;
}
