import type { Editor } from "@tiptap/core";
import { type Command, type EditorState, TextSelection } from "@tiptap/pm/state";

import type { Node } from "@tiptap/pm/model";

import type { BlockColor, ImageAlign } from "@/api/types";

import { focusText } from "../../focusText";
import { type FlatBlock, readBlocks, touchedRun } from "../../flat/model";
import { blockSelection, isAmongChosen } from "../select/blockSelection";
import {
  asOneStep,
  belowFamily,
  blockWithId,
  canEdit,
  idAt,
  runAsStep,
  type StepName,
} from "../steps";
import { hasLongLines, longLinesOf } from "../code/longLines";
import { storedAlign } from "../files/align";
import { openMenu } from "../suggest/suggest";

/**
 * How far a command of the menu reaches. Moving, copying and deleting take the blocks below along;
 * what a block is, and its colour, is its own.
 */
export type Reach = "family" | "alone";

/**
 * Whether the selection means the block already: the caret or marked text is in it and nowhere
 * else, or it is one of the chosen blocks. A command then finds the block by the selection as it
 * is, and whoever was writing there goes on where they were.
 */
function isMeant(state: EditorState, block: FlatBlock): boolean {
  const { selection } = state;
  const isWrittenIn =
    selection instanceof TextSelection && selection.from > block.pos && selection.to < block.end;
  return isWrittenIn || isAmongChosen(state, block.index);
}

/**
 * Does something to the block with that id, or to all chosen blocks when it is one of them. The
 * menu that asks for it may have been open for a while: the block is looked up now, and when
 * somebody has deleted it meanwhile nothing is done. The selection is moved to the block only when
 * it is elsewhere.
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
  if (!isMeant(state, block)) {
    const isAlone = reach === "alone" && block.node.isTextblock;
    const meant = isAlone
      ? TextSelection.create(state.doc, block.pos + 1)
      : blockSelection(state.doc, block.index);
    view.dispatch(state.tr.setSelection(meant));
  }
  runAsStep(editor, step, command);
  focusText(editor);
}

/** Gives every chosen block of the kind an attribute. So nobody's text is touched. */
const give =
  (isKind: (node: Node) => boolean, name: string, value: string | null): Command =>
  (state, dispatch) => {
    const { from, to } = touchedRun(state);
    const chosen = readBlocks(state.doc)
      .slice(from, to)
      .filter(({ node }) => isKind(node) && node.attrs[name] !== value);
    if (chosen.length === 0) return false;
    const { tr } = state;
    for (const { pos } of chosen) tr.setNodeAttribute(pos, name, value);
    dispatch?.(tr);
    return true;
  };

/** Gives every chosen callout the colour. */
export const paint = (color: BlockColor): Command =>
  give(({ attrs }) => attrs["kind"] === "callout", "color", color);

/** Breaks the long lines of every chosen block of code, or lets them scroll. */
export const wrapLines = (wrapped: boolean): Command =>
  give(hasLongLines, "longLines", longLinesOf(wrapped));

/** Puts every chosen picture there on its line. */
export const alignPictures = (align: ImageAlign): Command =>
  give(({ type }) => type.name === "image", "align", storedAlign(align));

/** An empty line below the block at `index` and its children, at its depth, with the caret in it. */
const lineBelow =
  (index: number): Command =>
  (state, dispatch) => {
    const blocks = readBlocks(state.doc);
    const block = blocks[index];
    if (!block) return false;
    const at = belowFamily(blocks, block);
    const tr = state.tr.insert(at, state.schema.node("textBlock", { indent: block.indent }));
    dispatch?.(tr.setSelection(TextSelection.create(tr.doc, at + 1)).scrollIntoView());
    return true;
  };

/** What "+" types to open the menu of blocks. */
const SIGN = "/";

/**
 * Takes the sign away again when its line holds nothing else: the person asked for a block and
 * chose none. It was never theirs, so it goes without a step of its own in the undo history, and
 * what undo takes back is the line.
 */
function takeBack(editor: Editor, id: string | null): void {
  const line = editor.isDestroyed ? null : blockWithId(editor, id);
  if (!line || !canEdit(editor) || line.node.textContent !== SIGN) return;
  const { state, view } = editor;
  const sign = state.tr.delete(line.pos + 1, line.end - 1);
  view.dispatch(sign.setMeta("addToHistory", false));
}

/** Waits until the menu that "+" opened in that line has closed, and then looks at what is left. */
function takeBackUnused(editor: Editor, id: string | null): void {
  const look = () => {
    if (openMenu(editor.state)) return;
    editor.off("transaction", look);
    // A choice takes the sign away itself, right after it has closed the menu.
    queueMicrotask(() => takeBack(editor, id));
  };
  editor.on("transaction", look);
  look();
}

/**
 * The "+" of the handle: an empty line below the block, with the menu of blocks open in it. An empty
 * line is used as it is. Closed without a choice, the menu leaves the line empty.
 */
export function addBelow(editor: Editor, id: string): void {
  const block = blockWithId(editor, id);
  if (!block) return;
  const isEmptyLine = block.node.type.name === "textBlock" && block.node.content.size === 0;
  const isDone = asOneStep(editor, "addBelow", () => {
    focusText(editor);
    const chain = editor.chain();
    if (isEmptyLine) chain.setTextSelection(block.pos + 1);
    else chain.command(({ state, dispatch }) => lineBelow(block.index)(state, dispatch));
    // Typed, so that the menu opens as if the person had typed it.
    chain.insertContent(SIGN).scrollIntoView().run();
  });
  if (isDone) takeBackUnused(editor, idAt(editor, editor.state.selection.$head.index(0)));
}
