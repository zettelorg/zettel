import type { Command, Transaction } from "@tiptap/pm/state";

import { MAX_INDENT } from "../schema/attributes";
import {
  type FlatBlock,
  readBlocks,
  type Run,
  storedIndent,
  touchedRun,
  withChildren,
} from "./model";

/**
 * Shifts the blocks of the run, which does not touch their text: an indent is an attribute. Counts
 * from the indent that was shown, so a shift by 0 closes the gaps a merge left.
 */
export function shift(
  tr: Transaction,
  blocks: readonly FlatBlock[],
  { from, to }: Run,
  by: number,
): void {
  for (const { node, pos, indent } of blocks.slice(from, to)) {
    const wanted = Math.min(Math.max(indent + by, 0), MAX_INDENT);
    if (wanted !== storedIndent(node)) tr.setNodeAttribute(pos, "indent", wanted);
  }
}

/**
 * For a change to the blocks above `index`: closes a gap that begins there, or the blocks in it
 * would now be shown at another depth, below another parent.
 */
export function closeGap(tr: Transaction, blocks: readonly FlatBlock[], index: number): void {
  const gap = blocks.findIndex(
    (block) => block.index >= index && storedIndent(block.node) === block.indent,
  );
  shift(tr, blocks, { from: index, to: gap === -1 ? blocks.length : gap }, 0);
}

function shiftSelected(by: 1 | -1): Command {
  return (state, dispatch) => {
    const blocks = readBlocks(state.doc);
    const run = withChildren(blocks, touchedRun(state));
    const [above, first] = [blocks[run.from - 1], blocks[run.from]];
    const canShift = by === 1 ? above && first && first.indent <= above.indent : first?.indent;
    if (!canShift) return false;
    const { tr } = state;
    shift(tr, blocks, run, by);
    closeGap(tr, blocks, run.to);
    if (!tr.docChanged) return false;
    dispatch?.(tr.scrollIntoView());
    return true;
  };
}

/** Tab: the selected blocks and their children go one level deeper, below the block above. */
export const indent: Command = shiftSelected(1);

export const outdent: Command = shiftSelected(-1);
