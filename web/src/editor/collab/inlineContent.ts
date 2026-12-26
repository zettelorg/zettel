import * as Y from "yjs";

import { inlineNodeAsText } from "../schema/inline";
import { type InlinePiece, setAttributes, sizeOfAll, textItems } from "./inlinePieces";

export const holdsInlineContent = (element: Y.XmlElement): boolean =>
  element.nodeName === "textBlock" || element.nodeName === "codeBlock";

const isAlive = (item: Y.Item): boolean => !item.deleted;

/** What a block shows, one entry per inline unit or, in a table, per row. Copies can be compared. */
function units(element: Y.XmlElement): string[] {
  return element.toArray().flatMap((child) => {
    if (child instanceof Y.XmlElement) return [child.toJSON()];
    if (!(child instanceof Y.XmlText)) return [];
    const alive = [...textItems(child, isAlive)].filter(({ item }) => isAlive(item));
    return alive.flatMap(({ text }) => text.split(""));
  });
}

/** True when everything in `copy` is in `keep` too, in the same order. */
export function addsNothing(copy: Y.XmlElement, keep: Y.XmlElement): boolean {
  const kept = units(keep);
  let next = 0;
  for (const unit of units(copy)) {
    next = kept.indexOf(unit, next) + 1;
    if (next === 0) return false;
  }
  return true;
}

/** Code holds text without marks. The binding stops on a block that breaks that rule. */
const asPlainText = (piece: InlinePiece): InlinePiece => ({
  type: "text",
  text: piece.type === "text" ? piece.text : inlineNodeAsText(piece.name, piece.attributes),
  marks: {},
});

/**
 * Inserts at the offset, or at the end if the block is shorter by now. Text of one piece goes in as
 * a whole: Yjs replaces both halves of an emoji that is stored in two parts.
 */
export function insertInline(
  element: Y.XmlElement,
  offset: number,
  pieces: readonly InlinePiece[],
): void {
  let at = offset;
  for (const piece of element.nodeName === "codeBlock" ? pieces.map(asPlainText) : pieces) {
    insertPiece(element, at, piece);
    at += sizeOfAll([piece]);
  }
}

/**
 * The child of a block an offset falls in, and how far into it. What is behind the end goes into the
 * last text: every client joins two texts that touch, each by copying, and that loses text.
 */
function childAt(element: Y.XmlElement, offset: number): { index: number; within: number } {
  const children = element.toArray();
  let within = Math.min(offset, units(element).length);
  for (const [index, child] of children.entries()) {
    if (child instanceof Y.XmlText && within <= child.length) return { index, within };
    if (within === 0) return { index, within };
    within -= child instanceof Y.XmlText ? child.length : 1;
  }
  return { index: children.length, within: 0 };
}

function insertPiece(element: Y.XmlElement, offset: number, piece: InlinePiece): void {
  const { index, within } = childAt(element, offset);
  const child = index < element.length ? element.get(index) : null;
  if (piece.type === "node") {
    const node = new Y.XmlElement(piece.name);
    if (child instanceof Y.XmlText && within > 0) splitText(element, index, child, within);
    element.insert(within > 0 ? index + 1 : index, [node]);
    setAttributes(node, piece.attributes);
  } else if (child instanceof Y.XmlText) {
    // A copy, because Yjs adds to the object.
    child.insert(within, piece.text, { ...piece.marks });
  } else {
    const text = new Y.XmlText();
    element.insert(index, [text]);
    text.insert(0, piece.text, { ...piece.marks });
  }
}

/** Moves what follows `at` into a text of its own. */
function splitText(element: Y.XmlElement, index: number, text: Y.XmlText, at: number): void {
  const tail: { text: string; marks: Record<string, unknown> }[] = [];
  let position = 0;
  for (const { item, text: run, marks } of textItems(text, isAlive)) {
    if (!isAlive(item)) continue;
    if (position + run.length > at)
      tail.push({ text: run.slice(Math.max(at - position, 0)), marks });
    position += run.length;
  }
  if (tail.length === 0) return;
  const rest = new Y.XmlText();
  element.insert(index + 1, [rest]);
  for (const run of tail) rest.insert(rest.length, run.text, { ...run.marks });
  text.delete(at, text.length - at);
}
