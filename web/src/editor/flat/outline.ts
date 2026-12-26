import type { Node } from "@tiptap/pm/model";

import { displayKind } from "../schema/kinds";
import { type FlatBlock, idOf, readBlocks } from "./model";

/** What a block shows that depends on the blocks around it. Derived, never stored. */
export interface OutlineItem {
  block: FlatBlock;
  /** For a numbered item. */
  number: number | null;
  isClosed: boolean;
  /** The outermost closed toggle that hides this block. */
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

export function readOutline(doc: Node, closed: ReadonlySet<string>): OutlineItem[] {
  const counter = new Counter();
  let hiding: { id: string; indent: number } | null = null;
  const items: OutlineItem[] = [];
  for (const block of readBlocks(doc)) {
    if (hiding && block.indent <= hiding.indent) hiding = null;
    const id = isToggle(block.node) ? idOf(block.node) : null;
    const isClosed = id !== null && closed.has(id);
    items.push({ block, number: counter.next(block), isClosed, hiddenBy: hiding?.id ?? null });
    if (isClosed) hiding ??= { id, indent: block.indent };
  }
  return items;
}
