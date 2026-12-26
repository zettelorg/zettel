import type { Editor } from "@tiptap/core";
import { type Command, TextSelection } from "@tiptap/pm/state";

import type { BlockColor } from "@/api/types";

import { readBlocks, subtreeEnd, touchedRun } from "../../flat/model";
import { BlockSelection, blockSelection } from "../select/blockSelection";
import { asOneStep, runAsStep } from "../steps";

/** Chooses the block at `index`, unless it is among the blocks that are chosen already. */
function choose(editor: Editor, index: number): void {
  const { state, view } = editor;
  const { selection } = state;
  const { from, to } = touchedRun(state);
  if (selection instanceof BlockSelection && index >= from && index < to) return;
  view.dispatch(state.tr.setSelection(blockSelection(state.doc, index)));
}

/** Does something to the block at `index`, or to all chosen blocks when it is one of them. */
export function onBlock(editor: Editor, index: number, command: Command): void {
  choose(editor, index);
  runAsStep(editor, command);
  editor.view.focus();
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
export function addBelow(editor: Editor, index: number): void {
  const block = readBlocks(editor.state.doc)[index];
  if (!block) return;
  const isEmptyLine = block.node.type.name === "textBlock" && block.node.content.size === 0;
  asOneStep(editor, () => {
    const chain = editor.chain().focus();
    if (isEmptyLine) chain.setTextSelection(block.pos + 1);
    else chain.command(({ state, dispatch }) => lineBelow(index)(state, dispatch));
    // Typed, so that the menu opens as if the person had typed it.
    chain.insertContent("/").run();
  });
}
