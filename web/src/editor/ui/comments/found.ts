import type { Node } from "@tiptap/pm/model";
import type { EditorState } from "@tiptap/pm/state";
import { ySyncPluginKey } from "@tiptap/y-tiptap";
import * as Y from "yjs";

import { idOf, readBlocks } from "../../flat/model";
import { byLetters, type Kept, lineOf, type Range } from "../kept";
import type { MarkedWords } from "./talk";

/** The line that the words stood in when they were marked. `null` for words in several blocks. */
export function lineWith({ doc }: EditorState, { from }: Range, { stood }: Kept): string | null {
  return stood === null ? null : lineOf(doc.resolve(from).parent);
}

/** Whether the letter that one end is tied to is still in the text. */
function isAlive(doc: Y.Doc, { item }: Y.RelativePosition): boolean {
  // An end of a whole text is tied to no letter.
  if (item === null || Y.getState(doc.store, item.client) <= item.clock) return item === null;
  return !Y.getItem(doc.store, item).deleted;
}

/** A line of the page, and where its text begins. */
interface Line {
  id: string | null;
  text: string;
  start: number;
}

const linesOf = (doc: Node): Line[] =>
  readBlocks(doc).flatMap(({ node, pos }) =>
    node.isTextblock ? [{ id: idOf(node), text: lineOf(node), start: pos + 1 }] : [],
  );

/** The place of `words` in the line, if they stand there. */
function wordsAt({ text, start }: Line, offset: number, words: string): Range | null {
  if (offset < 0 || !text.startsWith(words, offset)) return null;
  return { from: start + offset, to: start + offset + words.length };
}

/** The one place in the lines that has all of `whole`, or `null` for none and for several. */
function onlyPlace(lines: readonly Line[], whole: string): { line: Line; at: number } | null {
  const [only, second] = lines.filter(({ text }) => text.includes(whole));
  if (only === undefined || second !== undefined) return null;
  const at = only.text.indexOf(whole);
  return only.text.lastIndexOf(whole) === at ? { line: only, at } : null;
}

/**
 * The words in a block that was written anew, as when it is moved, split or joined: its letters are
 * new ones then. **They are the same words only if their whole line is there as it was**, so that
 * where they stand in it is where they stood. The same words elsewhere are other words.
 */
function inSameLine({ doc }: EditorState, { kept: { stood }, line }: MarkedWords): Range | null {
  if (stood === null || line === null) return null;
  const { offset, text, block } = stood;
  const lines = linesOf(doc);
  const home = lines.findIndex(({ id }) => id === block);
  const [mine, next] = home < 0 ? [] : lines.slice(home, home + 2);
  if (mine === undefined) {
    // Joined to the line above it, or under another name.
    const place = onlyPlace(lines, line);
    return place && wordsAt(place.line, place.at + offset, text);
  }
  if (mine.text === line) return wordsAt(mine, offset, text);
  // Split in two: the words are in one of the halves, or were cut through.
  if (next === undefined || mine.text + next.text !== line) return null;
  return wordsAt(mine, offset, text) ?? wordsAt(next, offset - mine.text.length, text);
}

/**
 * Where the words are now that a comment is written about. `null` once they are gone. **Never other
 * words**: neither ones that say the same somewhere else, nor what somebody has typed in their
 * place.
 */
export function placeOf(state: EditorState, words: MarkedWords): Range | null {
  const { kept } = words;
  const binding = ySyncPluginKey.getState(state)?.binding ?? null;
  if (binding === null) return null;
  const { doc } = binding;
  const isThere = isAlive(doc, kept.from) || isAlive(doc, kept.to);
  return (isThere ? byLetters(state, kept) : null) ?? inSameLine(state, words);
}
