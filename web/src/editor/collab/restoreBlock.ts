import * as Y from "yjs";

import { elementIn, insertBelow } from "./blocks";
import { holdsInlineContent, insertInline } from "./inlineContent";
import {
  type Attributes,
  type InlinePiece,
  inlineNodeIn,
  itemsOf,
  lastAttribute,
  lastAttributes,
  setAttributes,
  textItems,
} from "./inlinePieces";
import { liveBlockBefore } from "./lostContent";
import { TEXT_HOLDERS } from "./textSlots";

type Counts = (item: Y.Item) => boolean;

/** The attributes of a dead element that `count`. */
function attributesOf(element: Y.XmlElement, counts: Counts): Attributes {
  const all = lastAttributes(element);
  const names = [...element._map].flatMap(([name, item]) => (counts(item) ? [name] : []));
  return Object.fromEntries(
    Object.entries(all).filter(
      ([name]) => names.includes(name) && lastAttribute(element, name) !== undefined,
    ),
  );
}

/** The text and inline nodes of a dead element that `count`. */
function contentOf(element: Y.XmlElement, counts: Counts): InlinePiece[] {
  return [...itemsOf(element)].flatMap((child): InlinePiece[] => {
    const node = inlineNodeIn(child);
    if (node) {
      return counts(child)
        ? [{ type: "node", name: node.nodeName, attributes: attributesOf(node, counts) }]
        : [];
    }
    const type = child.content instanceof Y.ContentType ? child.content.type : null;
    if (!(type instanceof Y.XmlText)) return [];
    return [...textItems(type, counts)].flatMap(({ item, text, marks }) =>
      text !== null && counts(item) ? [{ type: "text" as const, text, marks }] : [],
    );
  });
}

const holdsText = ({ nodeName }: Y.XmlElement): boolean =>
  TEXT_HOLDERS.some((holder) => holder === nodeName);

/** Writes into `copy`, which is on the page and empty, what of `dead` counts. */
function fill(copy: Y.XmlElement, dead: Y.XmlElement, counts: Counts): void {
  setAttributes(copy, attributesOf(dead, counts));
  if (holdsText(dead)) {
    copy.insert(0, [new Y.XmlText()]);
    insertInline(copy, 0, contentOf(dead, counts));
    return;
  }
  for (const item of itemsOf(dead)) {
    const child = elementIn(item);
    if (!child || !counts(item)) continue;
    const inner = new Y.XmlElement(child.nodeName);
    copy.insert(copy.length, [inner]);
    fill(inner, child, counts);
  }
}

/**
 * Writes a dead block again where it was. A block of text is empty then, because its text comes back
 * with everything else that is known of it. The cells of a table have no names to be found by, so they
 * come with their text.
 */
export function restoreBlock(
  body: Y.XmlFragment,
  dead: Y.XmlElement,
  counts: Counts,
): Y.XmlElement {
  const block = new Y.XmlElement(dead.nodeName);
  insertBelow(body, liveBlockBefore(dead, body), block);
  if (holdsInlineContent(dead)) {
    setAttributes(block, attributesOf(dead, counts));
    block.insert(0, [new Y.XmlText()]);
  } else fill(block, dead, counts);
  return block;
}
