import * as Y from "yjs";

import { inlineNodeIn, itemsOf, lastAttributes } from "./inlinePieces";
import { containerOf, type DeleteSet } from "./lostContent";

/** Characters that were written one after the other, by the clocks of the client who did. */
export interface Span {
  client: number;
  clock: number;
  len: number;
}

/** The second says the same as the first, character by character. */
interface Link {
  from: Span;
  to: Span;
}

/** Characters that stand for some of those that were asked about, beginning with number `at`. */
export interface Kin extends Span {
  at: number;
}

/** What two spans have in common, as offsets in the first one. */
export function overlap(one: Span, other: Span): { from: number; end: number } | null {
  if (one.client !== other.client) return null;
  const from = Math.max(one.clock, other.clock) - one.clock;
  const end = Math.min(one.clock + one.len, other.clock + other.len) - one.clock;
  return from < end ? { from, end } : null;
}

/** What is left of a span without the parts that the others have. */
export function withoutAll(span: Kin, others: readonly Span[]): Kin[] {
  return others.reduce<Kin[]>(
    (left, other) =>
      left.flatMap((part) => {
        const common = overlap(part, other);
        if (!common) return [part];
        const { from, end } = common;
        return [
          { ...part, len: from },
          { ...part, clock: part.clock + end, at: part.at + end, len: part.len - end },
        ].filter(({ len }) => len > 0);
      }),
    [span],
  );
}

/** Text of one block, each character with its id. An inline node counts as one character. */
interface Run {
  text: string;
  ids: { client: number; clock: number }[];
}

/** Letters that no page has, to stand for inline nodes. */
const FIRST_NODE = 0xe000;

/** The items of a block that `counts`, as text. */
function runIn(container: Y.XmlElement, nodes: string[], counts: (item: Y.Item) => boolean): Run {
  const run: Run = { text: "", ids: [] };
  const add = ({ id }: Y.Item, text: string) => {
    run.text += text;
    for (let at = 0; at < text.length; at++) {
      run.ids.push({ client: id.client, clock: id.clock + at });
    }
  };
  for (const child of itemsOf(container)) {
    const node = inlineNodeIn(child);
    if (node && counts(child)) {
      const name = JSON.stringify([node.nodeName, lastAttributes(node)]);
      if (!nodes.includes(name)) nodes.push(name);
      add(child, String.fromCharCode(FIRST_NODE + nodes.indexOf(name)));
    }
    const type = child.content instanceof Y.ContentType ? child.content.type : null;
    if (!(type instanceof Y.XmlText)) continue;
    for (const item of itemsOf(type)) {
      if (item.content instanceof Y.ContentString && counts(item)) add(item, item.content.str);
    }
  }
  return run;
}

/** The length of what both texts end with. */
function commonEnd(one: string, other: string): number {
  let length = 0;
  while (
    length < one.length &&
    length < other.length &&
    one.at(-1 - length) === other.at(-1 - length)
  ) {
    length++;
  }
  return length;
}

/** Where one text was written again as part of the other: all of it, or its end. */
function findCopy(old: string, now: string): { from: number; to: number; len: number } | null {
  if (old === "" || now === "") return null;
  if (now.includes(old)) return { from: 0, to: now.indexOf(old), len: old.length };
  if (old.includes(now)) return { from: old.indexOf(now), to: 0, len: now.length };
  const len = commonEnd(old, now);
  return len === 0 ? null : { from: old.length - len, to: now.length - len, len };
}

/** The blocks and cells in which these characters or inline nodes are. */
function containersOf(items: readonly Y.Item[]): Set<Y.XmlElement> {
  const containers = new Set<Y.XmlElement>();
  for (const item of items) {
    if (!(item.content instanceof Y.ContentString) && !inlineNodeIn(item)) continue;
    const container = containerOf(item);
    if (container) containers.add(container);
  }
  return containers;
}

function deletedItems(transaction: Y.Transaction, set: DeleteSet): Y.Item[] {
  const items: Y.Item[] = [];
  Y.iterateDeletedStructs(transaction, set, (struct) => {
    if (struct instanceof Y.Item) items.push(struct);
  });
  return items;
}

/**
 * Remembers which text is a copy of which. Yjs cannot move text: splitting a block, joining or moving
 * it, or putting a page link into it deletes the text and writes it again. An undo that takes such a
 * copy away has to give back what it was copied from, and that can be gone meanwhile.
 */
export class Lineage {
  private readonly links: Link[] = [];

  add(from: Span, to: Span): void {
    this.links.push({ from, to });
  }

  /** Learns from a change made here. Must run in `afterTransaction`, while deleted text is known. */
  observe(transaction: Y.Transaction): void {
    const { doc, beforeState, deleteSet } = transaction;
    const from = beforeState.get(doc.clientID) ?? 0;
    if (deleteSet.clients.size === 0 || Y.getState(doc.store, doc.clientID) === from) return;
    const isNew = ({ id }: Y.Item) => id.client === doc.clientID && id.clock >= from;
    const wasThere = (item: Y.Item) => !isNew(item) && Y.isDeleted(deleteSet, item.id);
    const structs = doc.store.clients.get(doc.clientID) ?? [];
    const first = structs.findLastIndex(({ id }) => id.clock < from) + 1;
    const added = structs.slice(first).flatMap((one) => (one instanceof Y.Item ? [one] : []));
    const nodes: string[] = [];
    const old = [...containersOf(deletedItems(transaction, deleteSet))]
      .map((container) => runIn(container, nodes, wasThere))
      .filter(({ text }) => text !== "");
    if (old.length === 0) return;
    for (const container of containersOf(added)) this.match(old, runIn(container, nodes, isNew));
  }

  private match(old: readonly Run[], now: Run): void {
    const copies = old.flatMap((run) => {
      const copy = findCopy(run.text, now.text);
      return copy ? [{ ...copy, run }] : [];
    });
    const [best] = copies.toSorted((a, b) => b.len - a.len);
    if (!best) return;
    const { from, to, len, run } = best;
    this.link(run.ids.slice(from, from + len), now.ids.slice(to, to + len));
  }

  private link(old: Run["ids"], now: Run["ids"]): void {
    for (const [index, from] of old.entries()) {
      const to = now[index];
      if (!to) return;
      const last = this.links.at(-1);
      const isNext = index > 0 && last && follows(last.from, from) && follows(last.to, to);
      if (isNext) {
        last.from.len += 1;
        last.to.len += 1;
      } else this.links.push({ from: { ...from, len: 1 }, to: { ...to, len: 1 } });
    }
  }

  /** Learns what an undo has restored, from what it was to restore. */
  observeUndo(transaction: Y.Transaction, deletions: DeleteSet): void {
    for (const { id, length, redone } of deletedItems(transaction, deletions)) {
      if (!redone) continue;
      const { client, clock } = redone;
      this.add({ client: id.client, clock: id.clock, len: length }, { client, clock, len: length });
    }
  }

  /** Everything that says the same as the span, itself included, wherever it was copied. */
  kinOf(span: Span): Kin[] {
    const found: Kin[] = [];
    const open: Kin[] = [{ ...span, at: 0 }];
    for (let next = open.pop(); next; next = open.pop()) {
      for (const part of withoutAll(next, found)) {
        found.push(part);
        for (const { from, to } of this.links) {
          open.push(...counterpart(part, from, to), ...counterpart(part, to, from));
        }
      }
    }
    return found;
  }
}

const follows = ({ client, clock, len }: Span, next: { client: number; clock: number }): boolean =>
  next.client === client && next.clock === clock + len;

/** What stands on the other side of a link for the part of the span that is on this side. */
function counterpart(span: Kin, here: Span, there: Span): Kin[] {
  const common = overlap(span, here);
  if (!common) return [];
  const { from, end } = common;
  const clock = there.clock + span.clock + from - here.clock;
  return [{ client: there.client, clock, len: end - from, at: span.at + from }];
}
