import * as Y from "yjs";

import { contentOf, isAlive, isContent } from "./changes";
import { everythingIn, lastAttributes, nodeUnit } from "./inlinePieces";
import { containerOf } from "./lostContent";
import { firstNot, lastOf, type Span } from "./spans";

/** What each of the others wrote, dead or alive, in the order in which they did. */
export function addedByOthers({ doc, beforeState }: Y.Transaction): [number, Y.Item[]][] {
  return [...doc.store.clients].flatMap(([client, structs]): [number, Y.Item[]][] => {
    const from = beforeState.get(client) ?? 0;
    const added = structs.slice(firstNot(structs, ({ id }) => id.clock < from));
    const items = added.filter((one) => one instanceof Y.Item);
    return items.length > 0 ? [[client, items]] : [];
  });
}

/** Text that stands together. */
export interface Run {
  text: string;
  spans: Span[];
  /** The block or the cell that it is in. */
  holder: Y.XmlElement;
}

const outerOf = ({ parent }: Y.XmlElement): Y.XmlElement | null =>
  parent instanceof Y.XmlElement ? parent : null;

export function blockAround(element: Y.XmlElement): Y.XmlElement {
  const outer = outerOf(element);
  return outer ? blockAround(outer) : element;
}

/**
 * The text that `counts`, by what stands together in the blocks and cells where the items are. An
 * inline node is one for itself, as it can be all that is new. What does not count parts a text if it `isSeen`.
 */
export function runsOf(
  items: readonly Y.Item[],
  counts: (item: Y.Item) => boolean,
  isSeen = isAlive,
): Run[] {
  const holders = new Set(items.filter((item) => isContent(item) && counts(item)).map(containerOf));
  return [...holders].flatMap((holder) => (holder ? runsIn(holder, counts, isSeen) : []));
}

export function runsIn(
  holder: Y.XmlElement,
  counts: (item: Y.Item) => boolean,
  isSeen = isAlive,
): Run[] {
  const runs: Run[] = [];
  let open: Run | null = null;
  const add = (text: string, item: Y.Item): Run => {
    const run = open ?? { text: "", spans: [], holder };
    if (!open) runs.push(run);
    run.text += text;
    run.spans.push(...contentOf([item]));
    return run;
  };
  for (const { item, ...written } of everythingIn(holder)) {
    if (!counts(item)) {
      // What is dead and does not count stands between nothing.
      if (isSeen(item)) open = null;
    } else if (written.node) {
      open = null;
      add(nodeUnit(written.node.nodeName, lastAttributes(written.node)), item);
    } else {
      open = add(written.text, item);
    }
  }
  return runs;
}

/** Text of others in front of something else, which can be the old one that it was restored from. */
interface Restored {
  text: string;
  spans: Span[];
  before: Y.ID;
}

/** An undo writes a text in one piece, of which some can be gone when it comes. */
export function restoredBy(items: readonly Y.Item[]): Restored[] {
  const all: Restored[] = [];
  let next: Y.ID | null = null;
  for (const { id, length, content, rightOrigin } of items) {
    if (!rightOrigin || !(content instanceof Y.ContentString)) continue;
    const span = { client: id.client, clock: id.clock, len: length };
    const last = all.at(-1);
    const isNext = Y.compareIDs(next, id) && Y.compareIDs(last?.before ?? null, rightOrigin);
    if (last && isNext) {
      last.text += content.str;
      last.spans.push(span);
    } else all.push({ text: content.str, spans: [span], before: rightOrigin });
    next = Y.createID(id.client, id.clock + length);
  }
  return all;
}

/** Whoever deletes from one line into another one writes the rest of that behind the first one. */
export function restOf(runs: readonly Run[], text: string): Span[] | undefined {
  const isGone = ({ _item: item }: Y.XmlElement) => item?.deleted === true;
  const run = runs.find((one) => isGone(one.holder) && one.text.endsWith(text));
  return run && lastOf(run.spans, text.length);
}
