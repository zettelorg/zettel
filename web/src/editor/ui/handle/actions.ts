import type { Editor } from "@tiptap/core";
import { type Command, TextSelection } from "@tiptap/pm/state";

import type { BlockColor } from "@/api/types";

import { readBlocks, subtreeEnd, touchedRun } from "../../flat/model";
import { blockSelection, isAmongChosen } from "../select/blockSelection";
import { asOneStep, blockWithId, canEdit, runAsStep, type StepName } from "../steps";

/**
 * How far a command of the menu reaches. Moving, copying and deleting take the blocks below along;
 * what a block is, and its colour, is its own.
 */
export type Reach = "family" | "alone";

/**
 * Does something to the block with that id, or to all chosen blocks when it is one of them. The
 * menu that asks for it may have been open for a while: the block is looked up now, and when
 * somebody has deleted it meanwhile nothing is done.
 */
export function onBlock(
  editor: Editor,
  id: string,
  step: StepName,
  command: Command,
  reach: Reach = "family",
) {
  const block = blockWithId(editor, id);
  if (!block || !canEdit(editor)) return;
  const { state, view } = editor;
  if (!isAmongChosen(state, block.index)) {
    const isAlone = reach === "alone" && block.node.isTextblock;
    const meant = isAlone
      ? TextSelection.create(state.doc, block.pos + 1)
      : blockSelection(state.doc, block.index);
    view.dispatch(state.tr.setSelection(meant));
  }
  runAsStep(editor, step, command);
  view.focus();
}

/** Gives every chosen callout the colour. An attribute, so nobody's text is touched. */
export const paint =
  (color: BlockColor): Command =>
  (state, dispatch) => {
    const { from, to } = touchedRun(state);
    const callouts = readBlocks(state.doc)
      .slice(from, to)
      .filter(({ node }) => node.attrs["kind"] === "callout" && node.attrs["color"] !== color);
    if (callouts.length === 0) return false;
    const { tr } = state;
    for (const { pos } of callouts) tr.setNodeAttribute(pos, "color", color);
    dispatch?.(tr);
    return true;
  };

/** An empty line below the block at `index` and its children, at its depth, with the caret in it. */
const lineBelow =
  (index: number): Command =>
  (state, dispatch) => {
    const blocks = readBlocks(state.doc);
    const block = blocks[index];
    const last = blocks[subtreeEnd(blocks, index) - 1];
    if (!block || !last) return false;
    const tr = state.tr.insert(last.end, state.schema.node("textBlock", { indent: block.indent }));
    dispatch?.(tr.setSelection(TextSelection.create(tr.doc, last.end + 1)).scrollIntoView());
    return true;
  };

/**
 * The "+" of the handle: an empty line below the block, with the menu of blocks open in it. An empty
 * line is used as it is.
 */
export function addBelow(editor: Editor, id: string): void {
  const block = blockWithId(editor, id);
  if (!block) return;
  const isEmptyLine = block.node.type.name === "textBlock" && block.node.content.size === 0;
  asOneStep(editor, "addBelow", () => {
    const chain = editor.chain().focus();
    if (isEmptyLine) chain.setTextSelection(block.pos + 1);
    else chain.command(({ state, dispatch }) => lineBelow(block.index)(state, dispatch));
    // Typed, so that the menu opens as if the person had typed it.
    chain.insertContent("/").run();
  });
}
