import * as Y from "yjs";

import { elementIn } from "./blocks";
import { inlineNodeAsText, isInlineNode } from "../schema/inline";

/** Marks by the name Yjs stores them under. */
type Marks = Record<string, unknown>;

/** What the attributes of our inline nodes hold. */
export type Attributes = Record<string, string | number | boolean>;

/** Text with the same marks, or an inline node. Plain data, so it can outlive its document. */
export type InlinePiece =
  | { type: "text"; text: string; marks: Marks }
  | { type: "node"; name: string; attributes: Attributes };

/** Length in inline units, which are UTF-16 units and 1 per inline node. */
const sizeOf = (piece: InlinePiece): number => (piece.type === "text" ? piece.text.length : 1);

export const sizeOfAll = (pieces: readonly InlinePiece[]): number =>
  pieces.reduce((sum, piece) => sum + sizeOf(piece), 0);

/** Unicode's stand-in for an object in a text. */
const OBJECT = "\ufffc";

/**
 * An inline node as one unit of a block, for comparing blocks. Text has a unit per UTF-16 unit. What
 * is shown for the node in code follows, so that it can be found there.
 */
export const nodeUnit = (name: string, attributes: Attributes): string =>
  `${OBJECT}${inlineNodeAsText(name, attributes)}`;

/** The same as units of a code block. */
export const inCode = (units: readonly string[]): string[] =>
  units.flatMap((unit) => (unit.startsWith(OBJECT) ? unit.slice(OBJECT.length).split("") : [unit]));

export function* itemsOf(type: Y.XmlFragment | Y.XmlText): Generator<Y.Item> {
  for (let item = type._start; item; item = item.right) yield item;
}

export interface TextItem {
  item: Y.Item;
  /** `null` when it was deleted long enough ago that Yjs has dropped it. */
  text: string | null;
  marks: Marks;
}

function changed(marks: Marks, { key, value }: { key: string; value: unknown }): Marks {
  const { [key]: _replaced, ...others } = marks;
  return value === null ? others : { ...others, [key]: value };
}

/** The strings in a text, dead ones too, each with the marks set by the formats that `count`. */
export function* textItems(
  text: Y.XmlText,
  count: (format: Y.Item) => boolean,
): Generator<TextItem> {
  let marks: Marks = {};
  for (const item of itemsOf(text)) {
    const { content } = item;
    if (content instanceof Y.ContentString) yield { item, text: content.str, marks };
    else if (content instanceof Y.ContentDeleted) yield { item, text: null, marks };
    else if (content instanceof Y.ContentFormat && count(item)) marks = changed(marks, content);
  }
}

/** The last value of an attribute, which can be read even after the element was deleted. */
export function lastAttribute(element: Y.XmlElement, name: string): unknown {
  const values: unknown[] = element._map.get(name)?.content.getContent() ?? [];
  return values.at(-1);
}

export function lastAttributes(element: Y.XmlElement): Attributes {
  const attributes: Attributes = {};
  for (const name of element._map.keys()) {
    const value = lastAttribute(element, name);
    if (typeof value === "string" || typeof value === "number" || typeof value === "boolean") {
      attributes[name] = value;
    }
  }
  return attributes;
}

/** Yjs types attributes as strings, but stores numbers and booleans, and the binding does too. */
export function setAttributes(element: Y.XmlElement<Attributes>, attributes: Attributes): void {
  for (const [name, value] of Object.entries(attributes)) element.setAttribute(name, value);
}

/** The inline node an item holds, dead or alive. */
export function inlineNodeIn(item: Y.Item): Y.XmlElement | null {
  const element = elementIn(item);
  return element && isInlineNode(element.nodeName) ? element : null;
}

/** Text or an inline node of a block, dead or alive. */
type Written = { item: Y.Item; node: Y.XmlElement } | { item: Y.Item; node: null; text: string };

/** What was ever written in a block and is still known, in its order. */
export function* everythingIn(block: Y.XmlElement): Generator<Written> {
  for (const child of itemsOf(block)) {
    const node = inlineNodeIn(child);
    if (node) yield { item: child, node };
    const type = child.content instanceof Y.ContentType ? child.content.type : null;
    if (type instanceof Y.XmlText) yield* stringsIn(type);
  }
}

function* stringsIn(text: Y.XmlText): Generator<Written> {
  for (const item of itemsOf(text)) {
    if (item.content instanceof Y.ContentString) yield { item, node: null, text: item.content.str };
  }
}
