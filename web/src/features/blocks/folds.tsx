import { type ReactNode, useState } from "react";

import { BlockView } from "./block";
import { ALONE, type Look } from "./looks";
import type { BlockSources, ReadBlock } from "./sources";

/** Where what is below the block at `at` ends: at the next block that is not deeper than it. */
function endBelow(blocks: readonly ReadBlock[], at: number, to: number): number {
  const indent = blocks[at]?.indent ?? 0;
  let end = at + 1;
  while (end < to && (blocks[end]?.indent ?? 0) > indent) end += 1;
  return end;
}

/** Which toggles the reader has folded, by their places in the text. Kept nowhere. */
export function useFolds(blocks: readonly ReadBlock[]) {
  const [closed, setClosed] = useState<ReadonlySet<number>>(new Set());
  /** Folds the toggle at `at`, or unfolds it. */
  const turn = (at: number) =>
    setClosed((was) => {
      const now = new Set(was);
      if (!now.delete(at)) now.add(at);
      return now;
    });
  /** Unfolds whatever hides the block at `at`. */
  const show = (at: number) =>
    setClosed(
      (was) => new Set([...was].filter((one) => at <= one || at >= endBelow(blocks, one, blocks.length))),
    );
  return { closed, turn, show };
}

export interface FoldedProps {
  blocks: readonly ReadBlock[];
  looks: readonly Look[];
  sources: BlockSources;
  folds: ReturnType<typeof useFolds>;
  /** Which of the blocks: `[from, to)`. */
  from: number;
  to: number;
}

/**
 * Blocks from top to bottom, each toggle with the blocks below it in an element of their own that
 * the reader folds and unfolds. The text is a flat list, in which what is deeper than a toggle and
 * follows it is below it.
 */
export function Folded({ from, to, ...text }: FoldedProps) {
  const { blocks, looks, sources, folds } = text;
  const rows: ReactNode[] = [];
  let next = from;
  while (next < to) {
    const at = next;
    const block = blocks[at];
    if (block === undefined) break;
    next = block.content.type === "toggle" ? endBelow(blocks, at, to) : at + 1;
    const isOpen = !folds.closed.has(at);
    const fold = next > at + 1 ? { isOpen, turn: () => folds.turn(at) } : undefined;
    rows.push(
      // A stored text is not changed while it is shown, so the place of a block names it.
      <BlockView key={at} block={block} look={looks[at] ?? ALONE} sources={sources} fold={fold} />,
    );
    if (fold !== undefined) {
      rows.push(
        // Folded, it is hidden from everybody: it is not drawn, a screen reader does not read it and
        // Tab does not go into it.
        <div key={`below ${at}`} hidden={!isOpen}>
          <Folded {...text} from={at + 1} to={next} />
        </div>,
      );
    }
  }
  return rows;
}
