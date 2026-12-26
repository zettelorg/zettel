import type { Node } from "@tiptap/pm/model";
import { Selection, type SelectionBookmark } from "@tiptap/pm/state";
import type { Mappable } from "@tiptap/pm/transform";

import { type FlatBlock, readBlocks, subtreeEnd } from "../../flat/model";

/** Where the blocks at `first` to `last` begin and end, the children of the last included. */
function extent(blocks: readonly FlatBlock[], first: number, last: number): [number, number] {
  const from = blocks[first]?.pos ?? 0;
  const to = blocks[subtreeEnd(blocks, last) - 1]?.end ?? from;
  return [from, to];
}

/**
 * The block from `first` on whose last child is the block at `last`: a choice that ends with the
 * children of a block ends with that block.
 */
function parentEndingAt(blocks: readonly FlatBlock[], first: number, last: number): number {
  let parent = last;
  for (let index = last; index >= first; index--) {
    if (subtreeEnd(blocks, index) - 1 === last) parent = index;
    if (blocks[index]?.indent === 0) break;
  }
  return parent;
}

class BlockBookmark implements SelectionBookmark {
  private readonly anchor: number;
  private readonly head: number;

  constructor(anchor: number, head: number) {
    this.anchor = anchor;
    this.head = head;
  }

  map(mapping: Mappable): BlockBookmark {
    return new BlockBookmark(mapping.map(this.anchor), mapping.map(this.head));
  }

  resolve(doc: Node): Selection {
    return BlockSelection.around(doc, this.anchor, this.head);
  }
}

/**
 * Whole blocks, chosen as such: from the block the choice began at to the one it was extended to,
 * each with its children. The commands for blocks work on "the blocks the selection touches", so
 * they need nothing more than this to move, copy and delete what is chosen.
 */
export class BlockSelection extends Selection {
  /** The blocks counted from the top. The anchor is where the choice began. */
  readonly anchorIndex: number;
  readonly headIndex: number;

  constructor(doc: Node, anchorIndex: number, headIndex: number) {
    const blocks = readBlocks(doc);
    const [first, last] = [Math.min(anchorIndex, headIndex), Math.max(anchorIndex, headIndex)];
    const [from, to] = extent(blocks, first, last);
    const isForward = anchorIndex <= headIndex;
    super(doc.resolve(isForward ? from : to), doc.resolve(isForward ? to : from));
    this.anchorIndex = anchorIndex;
    this.headIndex = headIndex;
    // No caret and no marked text: the blocks themselves are drawn as chosen.
    this.visible = false;
  }

  /** The blocks between two positions, or the nearest caret when there are none. */
  static around(doc: Node, anchor: number, head: number): Selection {
    const [from, to] = [Math.min(anchor, head), Math.max(anchor, head)];
    const blocks = readBlocks(doc);
    const first = blocks.find((block) => block.end > from);
    const last = blocks.findLast((block) => block.pos < to);
    if (!first || !last || last.index < first.index) {
      return Selection.near(doc.resolve(Math.min(from, doc.content.size)));
    }
    const end = parentEndingAt(blocks, first.index, last.index);
    return anchor <= head
      ? new BlockSelection(doc, first.index, end)
      : new BlockSelection(doc, end, first.index);
  }

  map(doc: Node, mapping: Mappable): Selection {
    const isForward = this.anchor <= this.head;
    const anchor = mapping.map(this.anchor, isForward ? 1 : -1);
    const head = mapping.map(this.head, isForward ? -1 : 1);
    return BlockSelection.around(doc, anchor, head);
  }

  eq(other: Selection): boolean {
    return (
      other instanceof BlockSelection && other.anchor === this.anchor && other.head === this.head
    );
  }

  toJSON(): { type: string; anchor: number; head: number } {
    return { type: "blocks", anchor: this.anchor, head: this.head };
  }

  static override fromJSON(doc: Node, json: { anchor?: unknown; head?: unknown }): Selection {
    const { anchor, head } = json;
    if (typeof anchor !== "number" || typeof head !== "number") {
      throw new RangeError("A selection of blocks needs an anchor and a head");
    }
    return BlockSelection.around(doc, anchor, head);
  }

  /** What the binding keeps while it writes what others did, and makes the selection from again. */
  override getBookmark(): SelectionBookmark {
    return new BlockBookmark(this.anchor, this.head);
  }
}

Selection.jsonID("blocks", BlockSelection);

/** The block at `index`, with its children, chosen as a whole. */
export const blockSelection = (doc: Node, anchorIndex: number, headIndex = anchorIndex) =>
  new BlockSelection(doc, anchorIndex, headIndex);
