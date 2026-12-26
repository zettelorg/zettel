import * as Y from "yjs";

import { inlineNodeAsText, isInlineNode } from "../schema/inline";
import { isAlive, spansIn } from "./changes";
import { type Context, findPlace, type Match } from "./context";
import {
  inCode,
  type InlinePiece,
  lastAttributes,
  nodeUnit,
  setAttributes,
  sizeOfAll,
  textItems,
} from "./inlinePieces";
import { type Link, linksTo, SpanSet } from "./spans";

export const holdsInlineContent = (element: Y.XmlElement): boolean =>
  element.nodeName === "textBlock" || element.nodeName === "codeBlock";

/** The strings a text shows, with their marks. */
export const liveText = (text: Y.XmlText): { text: string; marks: Record<string, unknown> }[] =>
  [...textItems(text, isAlive)].flatMap(({ item, text: string, marks }) =>
    isAlive(item) && string !== null ? [{ text: string, marks }] : [],
  );

/** One inline unit of a block, or a row of a table. */
interface Unit {
  unit: string;
  marks: Record<string, unknown>;
}

function unitsWithMarks(element: Y.XmlElement): Unit[] {
  return element.toArray().flatMap((child): Unit[] => {
    if (child instanceof Y.XmlText) {
      return liveText(child).flatMap(({ text, marks }) =>
        text.split("").map((unit) => ({ unit, marks })),
      );
    }
    if (!(child instanceof Y.XmlElement)) return [];
    const { nodeName } = child;
    const unit = isInlineNode(nodeName)
      ? nodeUnit(nodeName, lastAttributes(child))
      : child.toJSON();
    return [{ unit, marks: {} }];
  });
}

/** What a block shows, one entry per inline unit or, in a table, per row. */
export const units = (element: Y.XmlElement): string[] =>
  unitsWithMarks(element).map(({ unit }) => unit);

/** True when all the text in `copy` is in `keep` too, in the same order and with its marks. */
export function hasAllOf(keep: Y.XmlElement, copy: Y.XmlElement): boolean {
  const kept = unitsWithMarks(keep);
  const holds = (own: Unit, wanted: Unit) =>
    own.unit === wanted.unit &&
    Object.entries(wanted.marks).every(
      ([name, value]) => JSON.stringify(own.marks[name]) === JSON.stringify(value),
    );
  let next = 0;
  for (const wanted of unitsWithMarks(copy)) {
    while (next < kept.length && !holds(kept[next] ?? { unit: "", marks: {} }, wanted)) next += 1;
    if (next === kept.length) return false;
    next += 1;
  }
  return true;
}

/** The place in a block, or in a copy of it, that the context describes. */
export function placeIn(element: Y.XmlElement, context: Context): Match {
  const { before, after, offset } = context;
  const isCode = element.nodeName === "codeBlock";
  const own = isCode ? { before: inCode(before), after: inCode(after), offset } : context;
  return findPlace(units(element), own);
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

/** Makes a place for an inline node: what is behind it in its text is written again. */
export function splitAt(element: Y.XmlElement, offset: number): Link[] {
  const { index, within } = childAt(element, offset);
  const child = index < element.length ? element.get(index) : null;
  return child instanceof Y.XmlText && within > 0 ? splitText(element, index, child, within) : [];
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
function splitText(element: Y.XmlElement, index: number, text: Y.XmlText, at: number): Link[] {
  const tail: { text: string; marks: Record<string, unknown> }[] = [];
  let position = 0;
  for (const { text: run, marks } of liveText(text)) {
    if (position + run.length > at)
      tail.push({ text: run.slice(Math.max(at - position, 0)), marks });
    position += run.length;
  }
  if (tail.length === 0) return [];
  const rest = new Y.XmlText();
  element.insert(index + 1, [rest]);
  for (const run of tail) rest.insert(rest.length, run.text, { ...run.marks });
  const wasThere = spansIn(text, isAlive);
  text.delete(at, text.length - at);
  const stays = new SpanSet(spansIn(text, isAlive));
  const moved = wasThere.flatMap((span) => [...stays.without(span)]);
  return linksTo(moved, spansIn(rest, isAlive));
}
