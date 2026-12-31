import type { EditorState } from "@tiptap/pm/state";

import type { Block, BlockId } from "@/api/types";

import { type Letters, lettersIn, placeOfLetters } from "../../collab/followed";
import { idOf, readBlocks } from "../../flat/model";
import type { Range } from "../kept";
import type { HelpPlace } from "./desk";
import { blockOf, lineOf } from "./fromPage";

/** What help is had with, from the moment that it was asked for. */
export type About =
  /** `said`: what the marked letters were then, to know whether somebody has changed them since. */
  | { is: "marked"; letters: Letters; said: string; blocks: Block[] }
  | { is: "below"; block: BlockId; before: Block[] };

/** As much of what stands before a place as a model needs to go on in its tone, in characters. */
const BEFORE = 2000;

/**
 * The marked text as blocks: of the first and the last one what is marked. A line in a cell of a table is a paragraph,
 * and a table that is marked in part goes as a whole.
 */
export function blocksIn(state: EditorState, { from, to }: Range): Block[] {
  const { doc } = state;
  const [$from, $to] = [doc.resolve(from), doc.resolve(to)];
  if ($from.depth > 1 && $from.sameParent($to)) {
    const text = lineOf(
      $from.parent.type.create(
        null,
        $from.parent.content.cut($from.parentOffset, $to.parentOffset),
      ),
    );
    return [{ id: null, indent: 0, content: { type: "paragraph", text } }];
  }
  return readBlocks(doc)
    .filter(({ pos, end }) => end > from && pos < to)
    .flatMap(({ node, pos }) => {
      if (!node.inlineContent) return blockOf(node);
      const inside = (at: number) => Math.max(0, Math.min(at - pos - 1, node.content.size));
      return blockOf(node.copy(node.content.cut(inside(from), inside(to))));
    });
}

/** What the marked text says, for whoever compares it: colours and comments are not a part of that. */
const saidIn = (state: EditorState, range: Range): string => JSON.stringify(blocksIn(state, range));

/** What stands above the end of a block, the last of it. */
function beforeEnd(state: EditorState, block: BlockId): Block[] {
  const blocks = readBlocks(state.doc);
  const at = blocks.findIndex(({ node }) => idOf(node) === block);
  const before: Block[] = [];
  let left = BEFORE;
  for (const { node } of blocks.slice(0, at + 1).toReversed()) {
    const { size } = node.content;
    // Of the last one its end is enough. Of the others nobody needs half.
    const isLong = node.inlineContent && size > left;
    if (isLong && before.length > 0) break;
    before.unshift(...blockOf(isLong ? node.copy(node.content.cut(size - left)) : node));
    left -= Math.min(size, left);
    if (left === 0) break;
  }
  return before;
}

/** `null` when nothing is there to help with: the text has gone in this moment. */
export function aboutOf(state: EditorState, place: HelpPlace): About | null {
  if (place.is === "below") {
    const { block } = place;
    return { is: "below", block, before: beforeEnd(state, block) };
  }
  const [letters, blocks] = [lettersIn(state, place.range), blocksIn(state, place.range)];
  return letters.length === 0 || blocks.length === 0
    ? null
    : { is: "marked", letters, blocks, said: JSON.stringify(blocks) };
}

/** Where it is now. `null` once it is gone. */
export function placeNow(state: EditorState, about: About): Range | null {
  if (about.is === "marked") return placeOfLetters(state, about.letters);
  const block = readBlocks(state.doc).find(({ node }) => idOf(node) === about.block);
  return block ? { from: block.pos + 1, to: Math.max(block.pos + 1, block.end - 1) } : null;
}

/** Whether the marked text is still what it was when help was asked for. */
export type Since = "same" | "changed" | "gone";

export function sinceOf(state: EditorState, about: About): Since {
  const now = placeNow(state, about);
  if (now === null) return "gone";
  return about.is === "below" || saidIn(state, now) === about.said ? "same" : "changed";
}
