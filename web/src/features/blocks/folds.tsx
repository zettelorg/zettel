import { type ReactNode, useState } from "react";

import { BlockView } from "./block";
import { ALONE, LEVELS, type Look } from "./looks";
import type { BlockSources, ReadBlock } from "./sources";

/** Whether what the block `fold` hides has ended at that block, by the rules of the editor (`editor/flat/outline.ts`). */
function endsAt(fold: ReadBlock, { indent, content }: ReadBlock): boolean {
  if (indent !== fold.indent) return indent < fold.indent;
  if (fold.content.type !== "heading") return true;
  return content.type === "heading" && LEVELS[content.level] <= LEVELS[fold.content.level];
}

/**
 * Where what is below the block at `at` ends: below a toggle at the next block that is not deeper than it, and below a
 * heading at the next one that is as large.
 */
function endBelow(blocks: readonly ReadBlock[], at: number, to: number): number {
  const fold = blocks[at];
  let end = at + 1;
  for (
    let block = blocks[end];
    fold && block && end < to && !endsAt(fold, block);
    block = blocks[end]
  ) {
    end += 1;
  }
  return end;
}

const FOLDS: readonly string[] = ["toggle", "heading"];

const NONE: ReadonlySet<number> = new Set();

/**
 * Which toggles and headings the reader has folded, by their places in the text. Kept nowhere. A text that has changed
 * while it was read has other blocks in those places, so there nothing is folded: nobody folded that.
 */
export function useFolds(blocks: readonly ReadBlock[]) {
  const [folded, setFolded] = useState({ blocks, closed: NONE });
  const closed = folded.blocks === blocks ? folded.closed : NONE;
  const setClosed = (next: (was: ReadonlySet<number>) => ReadonlySet<number>) =>
    setFolded((was) => ({ blocks, closed: next(was.blocks === blocks ? was.closed : NONE) }));
  /** Folds the toggle at `at`, or unfolds it. */
  const turn = (at: number) =>
    setClosed((was) => {
      const now = new Set(was);
      if (!now.delete(at)) now.add(at);
      return now;
    });
  /** Unfolds whatever hides the block at `at`, and what it hides itself. */
  const show = (at: number) =>
    setClosed(
      (was) =>
        new Set([...was].filter((one) => at < one || at >= endBelow(blocks, one, blocks.length))),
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
 * Blocks from top to bottom, each toggle and each heading with the blocks below it in an element of their own that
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
    next = FOLDS.includes(block.content.type) ? endBelow(blocks, at, to) : at + 1;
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
