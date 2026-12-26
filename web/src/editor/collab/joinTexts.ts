import * as Y from "yjs";

import { elementIn } from "./blocks";
import { isAlive, spansIn } from "./changes";
import { liveText } from "./inlineContent";
import { partOf, sideBySide, type Span } from "./spans";

/** Text that was written again, before and now. */
interface Again {
  from: Span;
  to: Span;
}

export interface Joined {
  copies: Again[];
  /** The text that is gone, without what was in it. */
  emptied: Span;
}

interface Pair {
  first: Y.XmlText;
  second: Y.XmlText;
  /** Of the second one. */
  index: number;
}

/** Two texts with nothing in between, of which this client wrote the second one. */
function findPair(block: Y.XmlElement): Pair | null {
  const client = block.doc?.clientID;
  let first: unknown = null;
  for (const [index, second] of block.toArray().entries()) {
    const isOwn = second._item?.id.client === client;
    if (first instanceof Y.XmlText && second instanceof Y.XmlText && isOwn) {
      return { first, second, index };
    }
    first = second;
  }
  return null;
}

/** Writes the second one again at the end of the first one. */
function append(doc: Y.Doc, first: Y.XmlText, second: Y.XmlText): Again[] {
  const old = spansIn(second, isAlive);
  const clock = Y.getState(doc.store, doc.clientID);
  // A copy, because Yjs adds to the object.
  for (const { text, marks } of liveText(second)) first.insert(first.length, text, { ...marks });
  const added = spansIn(first, ({ id }) => id.client === doc.clientID && id.clock >= clock);
  return Array.from(sideBySide(old, added), ({ one, at, other, otherAt, len }) => ({
    from: partOf(one, at, len),
    to: partOf(other, otherAt, len),
  }));
}

/**
 * When a page link between two texts goes away, or an undo brings a text back beside another one, the
 * binding makes one text of the two. It does so while it draws the page, and nobody learns that some
 * of the text is a copy. So this does the same before, and tells. Must run in `beforeObserverCalls`.
 */
export function joinTexts({ doc, changed }: Y.Transaction, origin: object): Joined[] {
  const joined: Joined[] = [];
  for (const [type, keys] of changed) {
    const block = keys.has(null) && type._item?.deleted === false ? elementIn(type._item) : null;
    for (let pair = block && findPair(block); block && pair; pair = findPair(block)) {
      const { first, second, index } = pair;
      const { client, clock } = second._item?.id ?? Y.createID(0, 0);
      doc.transact(() => {
        joined.push({ copies: append(doc, first, second), emptied: { client, clock, len: 1 } });
        block.delete(index, 1);
      }, origin);
    }
  }
  return joined;
}
