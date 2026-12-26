import type { EditorState } from "@tiptap/pm/state";

import { readBlocks, subtreeEnd } from "../../flat/model";
import { moveBlock } from "../../flat/moving";
import type { DropPlace } from "./held";

/** Where a block is drawn, from its top to its bottom. `null` for one that is hidden. */
export type Row = { top: number; bottom: number } | null;

/**
 * The block a pointer at height `y` would drop something above: the first whose middle is below the
 * pointer. The number of blocks stands for the end of the page.
 */
export function beforeAt(rows: readonly Row[], y: number): number {
  const index = rows.findIndex((row) => row !== null && y < (row.top + row.bottom) / 2);
  return index === -1 ? rows.length : index;
}

/**
 * Where the block at `index` would really land if it were dropped above `before` at the depth
 * `wanted`: the move itself is asked, on a copy, so the line never promises another place than the
 * drop gives. `null` when the drop would change nothing.
 */
export function landing(
  state: EditorState,
  index: number,
  before: number,
  wanted: number,
): DropPlace | null {
  const blocks = readBlocks(state.doc);
  const size = subtreeEnd(blocks, index) - index;
  let place: DropPlace | null = null;
  moveBlock(index, { before, indent: wanted })(state, (tr) => {
    const at = before > index ? before - size : before;
    const moved = readBlocks(tr.doc)[at];
    if (moved) place = { before, indent: moved.indent };
  });
  return place;
}
