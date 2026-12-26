import type { Node } from "@tiptap/pm/model";
import {
  type EditorState,
  NodeSelection,
  Selection,
  type SelectionBookmark,
} from "@tiptap/pm/state";
import type { Mappable } from "@tiptap/pm/transform";

import { type FlatBlock, idOf, readBlocks, subtreeEnd } from "../../flat/model";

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

/** What is chosen, by the ids of the blocks: their numbers change when somebody else edits. */
interface Chosen {
  ids: ReadonlySet<string>;
  anchor: string | null;
  head: string | null;
  isForward: boolean;
  /** Where the caret goes when none of the blocks is left. */
  from: number;
}

function chosenIn(selection: BlockSelection): Chosen {
  const { doc } = selection.$from;
  const ids = new Set<string>();
  doc.nodesBetween(selection.from, selection.to, (node) => {
    const id = idOf(node);
    if (id !== null) ids.add(id);
    return false;
  });
  const idAt = (index: number) => {
    const node = doc.maybeChild(index);
    return node ? idOf(node) : null;
  };
  return {
    ids,
    anchor: idAt(selection.anchorIndex),
    head: idAt(selection.headIndex),
    isForward: selection.anchorIndex <= selection.headIndex,
    from: selection.from,
  };
}

/** Which blocks are chosen still: those that were, and whatever stands below one of them now. */
function stillChosen(blocks: readonly FlatBlock[], ids: ReadonlySet<string>): boolean[] {
  let below = Infinity;
  return blocks.map(({ node, indent }) => {
    if (indent > below) return true;
    const id = idOf(node);
    const isChosen = id !== null && ids.has(id);
    below = isChosen ? indent : Infinity;
    return isChosen;
  });
}

/**
 * The same blocks in a page that others have changed. Blocks that no longer stand together are not
 * all chosen: the choice stays with the block it began at, and never takes in a block between them
 * that nobody chose.
 */
function chooseAgain(doc: Node, chosen: Chosen): Selection {
  const blocks = readBlocks(doc);
  const isChosen = stillChosen(blocks, chosen.ids);
  const indexOf = (id: string | null) =>
    id === null ? -1 : blocks.findIndex(({ node }) => idOf(node) === id);
  const start = [indexOf(chosen.anchor), indexOf(chosen.head), isChosen.indexOf(true)].find(
    (index) => index !== -1,
  );
  if (start === undefined) {
    return Selection.near(doc.resolve(Math.min(chosen.from, doc.content.size)));
  }
  let first = start;
  while (isChosen[first - 1] === true) first--;
  let end = start;
  while (isChosen[end + 1] === true) end++;
  const last = parentEndingAt(blocks, first, end);
  return chosen.isForward
    ? new BlockSelection(doc, first, last)
    : new BlockSelection(doc, last, first);
}

/**
 * What the binding keeps while it writes what others did, and makes the selection from again. It
 * holds ids, not positions: a block that somebody moves is written anew, and a position beside it
 * would then stand beside another block.
 */
class BlockBookmark implements SelectionBookmark {
  private readonly selection: BlockSelection;
  /** Read when it is first needed: a bookmark is taken at every change, and seldom used. */
  private chosen: Chosen | null = null;

  constructor(selection: BlockSelection) {
    this.selection = selection;
  }

  map(): this {
    return this;
  }

  resolve(doc: Node): Selection {
    this.chosen ??= chosenIn(this.selection);
    return chooseAgain(doc, this.chosen);
  }
}

/**
 * Whole blocks, chosen as such: from the block the choice began at to the one it was extended to,
 * each with its children. The commands for blocks work on "the blocks the selection touches", so
 * they need nothing more than this to move, copy and delete what is chosen.
 *
 * It counts as a selection that is shown, although the blocks are drawn as chosen and the browser's
 * own marks are hidden on them (`select.css`): for one that is not shown ProseMirror writes a class
 * on the page, and the browser then works out the style of every block of a long page again.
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

  override getBookmark(): SelectionBookmark {
    return new BlockBookmark(this);
  }
}

Selection.jsonID("blocks", BlockSelection);

/** The block at `index`, with its children, chosen as a whole. */
export const blockSelection = (doc: Node, anchorIndex: number, headIndex = anchorIndex) =>
  new BlockSelection(doc, anchorIndex, headIndex);

/** Whether the block at `index` is one of the chosen blocks, or stands below one of them. */
export function isAmongChosen({ selection }: EditorState, index: number): boolean {
  if (!(selection instanceof BlockSelection)) return false;
  return index >= selection.$from.index(0) && index < selection.$to.index(0);
}

/**
 * Whether whole blocks are selected, and no text: blocks that were chosen, or one block of the page
 * that the arrow keys or a click selected, such as a picture. What is typed never takes their place.
 */
export function holdsBlocks({ selection }: EditorState): boolean {
  if (selection instanceof BlockSelection) return true;
  return (
    selection instanceof NodeSelection && selection.node.isBlock && selection.$from.depth === 0
  );
}
