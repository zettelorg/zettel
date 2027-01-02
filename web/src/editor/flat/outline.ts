import type { Node } from "@tiptap/pm/model";

import { displayKind, displayLevel } from "../schema/kinds";
import { type FlatBlock, idOf, isTextBlock, readBlocks } from "./model";

/** What a block shows that depends on the blocks around it. Derived, never stored. */
export interface OutlineItem {
  block: FlatBlock;
  /** For a numbered item. */
  number: number | null;
  isClosed: boolean;
  /** For a heading: whether anything is below it. */
  canFold: boolean;
  /** The outermost closed toggle or heading that hides this block. */
  hiddenBy: string | null;
}

/** Numbers the items of each level. Anything else at a level ends the list there and below. */
class Counter {
  private readonly numbers: number[] = [];

  next({ indent, node }: FlatBlock): number | null {
    if (displayKind(node.attrs["kind"]) !== "numbered") {
      this.numbers.length = Math.min(this.numbers.length, indent);
      return null;
    }
    const start: unknown = node.attrs["start"];
    const number = typeof start === "number" ? start : (this.numbers[indent] ?? 0) + 1;
    this.numbers.length = Math.min(this.numbers.length, indent + 1);
    this.numbers[indent] = number;
    return number;
  }
}

export const isToggle = (node: Node): boolean => node.attrs["kind"] === "toggle";

const isHeading = (node: Node): boolean =>
  isTextBlock(node) && displayKind(node.attrs["kind"]) === "heading";

/** Whether somebody can fold what is below such a block. */
export const isFoldable = (node: Node): boolean => isToggle(node) || isHeading(node);

/**
 * Whether what stands below a toggle or a heading has ended at that block. A toggle has the blocks that are deeper than it.
 * A heading has all that follows it beside it, up to the next heading that is as large or larger.
 */
function endsAt(fold: FlatBlock, block: FlatBlock): boolean {
  if (block.indent !== fold.indent) return block.indent < fold.indent;
  if (isToggle(fold.node)) return true;
  const levels = [block.node, fold.node].map(({ attrs }) => displayLevel(attrs["level"]));
  return isHeading(block.node) && (levels[0] ?? 0) <= (levels[1] ?? 0);
}

/** Index just after the last block that the toggle or the heading at `index` hides when it is closed. */
export function foldEnd(blocks: readonly FlatBlock[], index: number): number {
  const fold = blocks[index];
  let end = index + 1;
  for (let block = blocks[end]; fold && block && !endsAt(fold, block); block = blocks[end]) end++;
  return end;
}

/** Whether the toggle or the heading has anything below it. */
function hasBelow(blocks: readonly FlatBlock[], fold: FlatBlock): boolean {
  const next = blocks[fold.index + 1];
  return next !== undefined && !endsAt(fold, next);
}

export function readOutline(doc: Node, closed: ReadonlySet<string>): OutlineItem[] {
  const counter = new Counter();
  const blocks = readBlocks(doc);
  let hiding: { id: string; fold: FlatBlock } | null = null;
  const items: OutlineItem[] = [];
  for (const block of blocks) {
    if (hiding && endsAt(hiding.fold, block)) hiding = null;
    const id = isFoldable(block.node) ? idOf(block.node) : null;
    const isClosed = id !== null && closed.has(id);
    items.push({
      block,
      number: counter.next(block),
      isClosed,
      canFold: isHeading(block.node) && hasBelow(blocks, block),
      hiddenBy: hiding?.id ?? null,
    });
    if (isClosed) hiding ??= { id, fold: block };
  }
  return items;
}
