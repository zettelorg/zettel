import type { EditorState } from "@tiptap/pm/state";

import type { Block, BlockId, Inline } from "@/api/types";

import { edgesAround } from "../../collab/characters";
import { type Letters, lettersIn, placeOfLetters } from "../../collab/followed";
import { idOf, readBlocks } from "../../flat/model";
import type { Range } from "../kept";
import type { HelpPlace } from "./desk";
import { blockOf } from "./fromPage";
import { blocksIn, isInCell, sentIndents, withTables, wordsIn } from "./marked";

/** What help is had with, from the moment that it was asked for. */
export type About =
  /** `said`: what the marked letters were then, to know whether somebody has changed them since. */
  | {
      is: "marked";
      letters: Letters;
      said: string;
      blocks: Block[];
      /** It is a part of one cell, where there is room for words alone. */
      isInTable: boolean;
    }
  | { is: "below"; block: BlockId; before: Block[] };

/** As much of what stands before a place as a model needs to go on in its tone, in characters. */
const BEFORE = 2000;

/** What the marked text says, for whoever compares it: colours and comments are not a part of that. */
const saidIn = (state: EditorState, range: Range): string => JSON.stringify(blocksIn(state, range));

/** The last lines of a table that is too large to go along: words are what a model goes on from. */
function lastRows({ content }: Block, most: number): Block[] {
  if (content.type !== "table") return [];
  const lines: Block[] = [];
  let left = most;
  for (const { cells } of content.rows.toReversed()) {
    const text = cells.flatMap(({ text: line }, n): Inline[] =>
      n === 0 ? line : [{ type: "text", text: " | ", marks: [] }, ...line],
    );
    const size = text.reduce((sum, one) => sum + (one.type === "text" ? one.text.length : 1), 0);
    if (size > left) break;
    left -= size;
    lines.unshift({ id: null, indent: 0, content: { type: "paragraph", text } });
  }
  return lines;
}

/** What stands above the end of a block, the last of it. */
function beforeEnd(state: EditorState, block: BlockId): Block[] {
  const blocks = readBlocks(state.doc);
  const at = blocks.findIndex(({ node }) => idOf(node) === block);
  const before: Block[] = [];
  let left = BEFORE;
  for (const { node } of blocks.slice(0, at + 1).toReversed()) {
    const { size } = node.content;
    if (size <= left) {
      before.unshift(...blockOf(node));
      left -= size;
      continue;
    }
    // Of the last one its end is enough. Of the others nobody needs half.
    if (before.length > 0) break;
    if (node.inlineContent) {
      const text = node.textBetween(0, size, "\ufffc", "\ufffc");
      const [, start] = edgesAround(text, size - left);
      before.unshift(...blockOf(node.cut(start)));
    } else before.unshift(...blockOf(node).flatMap((table) => lastRows(table, left)));
    break;
  }
  const indents = sentIndents(before.map(({ indent }) => indent));
  return before.map((one, n) => ({ ...one, indent: indents[n] ?? 0 }));
}

/** `null` when nothing is there to help with: only space is marked, or the text has gone in this moment. */
export function aboutOf(state: EditorState, place: HelpPlace): About | null {
  if (place.is === "below") {
    const { block } = place;
    return { is: "below", block, before: beforeEnd(state, block) };
  }
  const words = wordsIn(state.doc, place.range);
  if (words === null) return null;
  const letters = lettersIn(state, withTables(state.doc, words));
  const range = placeOf(state, letters);
  if (range === null) return null;
  const blocks = blocksIn(state, range);
  return blocks.length === 0
    ? null
    : {
        is: "marked",
        letters,
        blocks,
        said: JSON.stringify(blocks),
        isInTable: isInCell(state.doc, range),
      };
}

/** Where the letters are, and with them all of a table that they begin or end in: somebody can have added a row. */
function placeOf(state: EditorState, letters: Letters): Range | null {
  const range = placeOfLetters(state, letters);
  return range && withTables(state.doc, range);
}

/** Where it is now. `null` once it is gone. */
export function placeNow(state: EditorState, about: About): Range | null {
  if (about.is === "marked") return placeOf(state, about.letters);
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
