import type { BlockColor, HeadingLevel } from "@/api/types";

import type { ReadBlock } from "./sources";

export const LEVELS: Record<HeadingLevel, number> = { one: 1, two: 2, three: 3 };

/** A callout or a quote that the blocks below it stand in. */
export interface Frame {
  kind: "callout" | "quote";
  color: BlockColor | null;
  indent: number;
}

/** What a block is drawn with because of the blocks around it. Derived, never stored. */
export interface Look {
  /** For a numbered item. */
  number: number | null;
  /** The callout or the quote it stands in. */
  frame: Frame | null;
  /** It is a callout or a quote with blocks in it. */
  opensFrame: boolean;
  /** It is the last block of a callout or a quote. */
  endsFrame: boolean;
}

/** Of a block that is drawn alone. */
export const ALONE: Look = { number: null, frame: null, opensFrame: false, endsFrame: false };

/** Numbers the items of each level. Anything else at a level ends the list there and below. */
class Counter {
  private readonly numbers: number[] = [];

  next({ indent, content }: ReadBlock): number | null {
    if (content.type !== "numbered") {
      this.numbers.length = Math.min(this.numbers.length, indent);
      return null;
    }
    const number = content.start ?? (this.numbers[indent] ?? 0) + 1;
    this.numbers.length = Math.min(this.numbers.length, indent + 1);
    this.numbers[indent] = number;
    return number;
  }
}

interface Open extends Frame {
  /** The block itself, and the last block inside it so far. */
  index: number;
  last: number;
}

function frameOf({ content, indent }: ReadBlock, index: number): Open | null {
  if (content.type === "callout") {
    return { kind: "callout", color: content.color, indent, index, last: index };
  }
  return content.type === "quote"
    ? { kind: "quote", color: null, indent, index, last: index }
    : null;
}

/** Follows the callouts and quotes of a text from top to bottom, and the blocks that stand in them. */
class Frames {
  /** The places of the blocks that open a frame, and of those that end one. */
  readonly opening = new Set<number>();
  readonly ending = new Set<number>();
  private readonly open: Open[] = [];

  /** A frame that nothing stands in is no box: only the block itself is drawn. */
  private close(frame: Open | undefined): void {
    if (frame === undefined || frame.last === frame.index) return;
    this.opening.add(frame.index);
    this.ending.add(frame.last);
  }

  /** The frame that the block at `index` stands in. The block may open one itself. */
  next(block: ReadBlock, index: number): Frame | null {
    while ((this.open.at(-1)?.indent ?? -1) >= block.indent) this.close(this.open.pop());
    const around = this.open.at(-1);
    for (const frame of this.open) frame.last = index;
    const own = frameOf(block, index);
    if (own) this.open.push(own);
    return around ? { kind: around.kind, color: around.color, indent: around.indent } : null;
  }

  /** The text has ended, and with it every frame that was still open. */
  end(): void {
    for (const frame of this.open) this.close(frame);
  }
}

/**
 * What each block of a text is drawn with: the number of a list item, and its part of the callout
 * or the quote it stands in. The rules are the editor's (`editor/flat/outline.ts` and
 * `editor/ui/blocks/frames.ts`), so that a page reads the same where it cannot be changed.
 */
export function looksOf(blocks: readonly ReadBlock[]): Look[] {
  const counter = new Counter();
  const frames = new Frames();
  const drawn = blocks.map((block, index) => ({
    number: counter.next(block),
    frame: frames.next(block, index),
  }));
  frames.end();
  return drawn.map((look, index) => ({
    ...look,
    opensFrame: frames.opening.has(index),
    endsFrame: frames.ending.has(index),
  }));
}
