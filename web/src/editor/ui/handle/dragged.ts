import type { Editor } from "@tiptap/core";
import type { EditorState } from "@tiptap/pm/state";

import { focusText } from "../../focusText";
import { type FlatBlock, idOf, readBlocks, subtreeEnd } from "../../flat/model";
import { moveBlock } from "../../flat/moving";
import { BlockSelection, blockSelection, isAmongChosen } from "../select/blockSelection";
import { asOneStep, blockWithId } from "../steps";
import { landing } from "./drop";
import type { DropPlace } from "./held";

/** The chosen blocks that are no child of another chosen one: moving them moves all that is chosen. */
function chosenRoots(state: EditorState, blocks: readonly FlatBlock[]): FlatBlock[] {
  const { $from, $to } = state.selection;
  const roots: FlatBlock[] = [];
  for (let index = $from.index(0); index < $to.index(0); index = subtreeEnd(blocks, index)) {
    const block = blocks[index];
    if (block) roots.push(block);
  }
  return roots;
}

/**
 * What a drag of the block with that id takes along: all chosen blocks when it is one of them, else
 * only itself. By id, because a drag lasts, and others go on editing meanwhile.
 */
export function draggedWith(editor: Editor, id: string): string[] {
  const { state } = editor;
  const blocks = readBlocks(state.doc);
  const grabbed = blocks.find(({ node }) => idOf(node) === id);
  if (!grabbed) return [];
  if (!(state.selection instanceof BlockSelection) || !isAmongChosen(state, grabbed.index)) {
    return [id];
  }
  return chosenRoots(state, blocks).flatMap(({ node }) => idOf(node) ?? []);
}

/** Those of the dragged blocks that are still on the page, in the order they were taken in. */
function present(blocks: readonly FlatBlock[], ids: readonly string[]): FlatBlock[] {
  return ids.flatMap((id) => blocks.find(({ node }) => idOf(node) === id) ?? []);
}

/** Whether the blocks stand one below the other, so that dropping them among themselves moves none. */
function standTogether(blocks: readonly FlatBlock[], dragged: readonly FlatBlock[]): boolean {
  return dragged.every((block, at) => {
    const above = dragged[at - 1];
    return !above || block.index === subtreeEnd(blocks, above.index);
  });
}

/**
 * Where the dragged blocks would land if they were dropped above `before` at the depth `wanted`, or
 * `null` when the drop would change nothing. Several blocks land where the first of them lands.
 */
export function landingOf(
  state: EditorState,
  ids: readonly string[],
  before: number,
  wanted: number,
): DropPlace | null {
  const blocks = readBlocks(state.doc);
  const dragged = present(blocks, ids);
  const [first, last] = [dragged[0], dragged.at(-1)];
  if (!first || !last) return null;
  if (dragged.length === 1) return landing(state, first.index, before, wanted);
  const isInside = dragged.some(
    ({ index }) => before > index && before < subtreeEnd(blocks, index),
  );
  const isAmong = before >= first.index && before <= subtreeEnd(blocks, last.index);
  if (isInside || (isAmong && standTogether(blocks, dragged))) return null;
  return landing(state, first.index, before, wanted) ?? { before, indent: first.indent };
}

interface Moved {
  /** Where the next block goes: below this one and its children. */
  below: number;
  /** How much deeper the block stands than it did. */
  deeper: number;
}

/** Moves one block above the block at `before`, as deep as `depth` says for it. */
function moveTo(
  editor: Editor,
  id: string,
  before: number,
  depth: (block: FlatBlock) => number,
): Moved | null {
  const block = blockWithId(editor, id);
  if (!block) return null;
  const move = moveBlock(block.index, { before, indent: depth(block) });
  move(editor.state, (tr) => editor.view.dispatch(tr));
  const moved = blockWithId(editor, id);
  if (!moved) return null;
  const below = subtreeEnd(readBlocks(editor.state.doc), moved.index);
  return { below, deeper: moved.indent - block.indent };
}

/** Chooses the blocks with those ids, with their children, so that the eye finds them again. */
function choose(editor: Editor, ids: readonly string[]): void {
  const { state, view } = editor;
  const dragged = present(readBlocks(state.doc), ids);
  const [first, last] = [dragged[0], dragged.at(-1)];
  if (!first || !last) return;
  view.dispatch(state.tr.setSelection(blockSelection(state.doc, first.index, last.index)));
}

/**
 * Drops the dragged blocks at the place, in their order and each with its children, as one step of
 * the undo history, and leaves them chosen. The blocks are looked up by their ids at this moment;
 * one that somebody deleted during the drag is left out.
 */
export function dropBlocks(editor: Editor, ids: readonly string[], place: DropPlace): void {
  const isDone = asOneStep(editor, "dragBlocks", () => {
    let before = place.before;
    let deeper: number | null = null;
    for (const id of ids) {
      // The first block lands as deep as the line says. The others keep their depth beside it.
      const by = deeper;
      const depth = (block: FlatBlock) => (by === null ? place.indent : block.indent + by);
      const moved = moveTo(editor, id, before, depth);
      if (!moved) continue;
      deeper ??= moved.deeper;
      before = moved.below;
    }
  });
  if (!isDone) return;
  choose(editor, ids);
  focusText(editor);
}
