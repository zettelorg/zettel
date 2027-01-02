import type { Node } from "@tiptap/pm/model";
import type { EditorState } from "@tiptap/pm/state";

import { isTextBlock } from "../../flat/model";
import { displayKind, displayLevel, type HeadingLevel } from "../../schema/kinds";

/** A heading of the page, as a list of them shows it. */
export interface Heading {
  /** Which block of the page it is, from the top. */
  index: number;
  level: HeadingLevel;
  text: string;
}

/** What stands for something in a line that is no text: the title of a page, the name of a person. */
export type LeafWords = (node: Node) => string;

/** The headings with words in them, from top to bottom. */
function headingsOf(doc: Node, words: LeafWords): Heading[] {
  const found: Heading[] = [];
  doc.forEach((node, _pos, index) => {
    if (!isTextBlock(node) || displayKind(node.attrs["kind"]) !== "heading") return;
    const text = node.textBetween(0, node.content.size, "", words).trim();
    if (text !== "") found.push({ index, level: displayLevel(node.attrs["level"]), text });
  });
  return found;
}

const isSame = (some: readonly Heading[], others: readonly Heading[]): boolean =>
  some.length === others.length &&
  some.every((one, at) => {
    const other = others[at];
    return one.index === other?.index && one.level === other.level && one.text === other.text;
  });

/**
 * Reads the headings out of a page again and again, and gives the same list for as long as it says the same: a letter
 * that is typed in a paragraph draws nothing.
 */
export function headingReader(words: LeafWords): (state: EditorState) => readonly Heading[] {
  let doc: Node | null = null;
  let last: readonly Heading[] = [];
  return (state) => {
    if (state.doc === doc) return last;
    doc = state.doc;
    const now = headingsOf(doc, words);
    if (!isSame(now, last)) last = now;
    return last;
  };
}
