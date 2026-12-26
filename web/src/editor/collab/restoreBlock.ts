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

/**
 * Yjs notes on what it restores where that is now. Without the same note here, the next undo or redo
 * would restore the dead one as well, as an empty block or table beside the one that is back.
 */
function noteRestored(dead: Y.Item | null, { _item: item }: Y.XmlElement | Y.XmlText): void {
  if (dead && item) dead.redone = item.id;
}

/** Gives the block an empty text, which takes the place of those in the dead one. */
function addText(copy: Y.XmlElement, dead: Y.XmlElement): void {
  const text = new Y.XmlText();
  copy.insert(0, [text]);
  for (const item of itemsOf(dead)) {
    const isText = item.content instanceof Y.ContentType && item.content.type instanceof Y.XmlText;
    if (isText && item.redone === null) noteRestored(item, text);
  }
}

/** Writes into `copy`, which is on the page and empty, what of `dead` counts. */
function fill(copy: Y.XmlElement, dead: Y.XmlElement, counts: Counts): void {
  setAttributes(copy, attributesOf(dead, counts));
  if (holdsText(dead)) {
    addText(copy, dead);
    insertInline(copy, 0, contentOf(dead, counts));
    return;
  }
  for (const item of itemsOf(dead)) {
    const child = elementIn(item);
    if (!child || !counts(item)) continue;
    const inner = new Y.XmlElement(child.nodeName);
    copy.insert(copy.length, [inner]);
    noteRestored(item, inner);
    fill(inner, child, counts);
  }
}

/**
 * Writes dead blocks again where they were. A block of text is empty then, because its text comes back
 * with everything else that is known of it. The cells of a table have no names to be found by, so they
 * come with their text. Calls back with each block and the new one.
 */
export function restoreBlocks(
  body: Y.XmlFragment,
  all: readonly Y.XmlElement[],
  counts: Counts,
  done: (dead: Y.XmlElement, block: Y.XmlElement) => void,
): void {
  const restored = new Map<Y.Item | null, Y.XmlElement>();
  for (const dead of all) {
    const block = new Y.XmlElement(dead.nodeName);
    insertBelow(body, liveBlockBefore(dead, body, restored), block);
    restored.set(dead._item, block);
    noteRestored(dead._item, block);
    if (holdsInlineContent(dead)) {
      setAttributes(block, attributesOf(dead, counts));
      addText(block, dead);
    } else fill(block, dead, counts);
    done(dead, block);
  }
}
