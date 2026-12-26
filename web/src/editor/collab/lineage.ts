import * as Y from "yjs";

import { inlineNodeAsText } from "../schema/inline";
import { elementIn, originalId } from "./blocks";
import { everythingIn, inlineNodeIn, lastAttribute, lastAttributes } from "./inlinePieces";
import { containerOf, type DeleteSet } from "./lostContent";
import { common, firstNot, itemsIn, type Span, SpanSet } from "./spans";

/** Characters that were written again, with those they were first typed as. As long as each other. */
export interface Copied {
  span: Span;
  root: Span;
}

/** What somebody meant with an edit. Everything else in it only writes again what was there. */
export interface Edit {
  typed: Span[];
  discarded: Span[];
  /** Blocks by their id. */
  created: Set<string>;
  removed: Set<string>;
}

export const noEdit = (): Edit => ({
  typed: [],
  discarded: [],
  created: new Set(),
  removed: new Set(),
});

/** The part of a copy that belongs to `part` of its root. */
export const ofRoot = ({ span, root }: Copied, part: Span): Span => ({
  client: span.client,
  clock: span.clock + part.clock - root.clock,
  len: part.len,
});

/** Text of one block, each character with its id. */
interface Run {
  id: string | null;
  isCode: boolean;
  text: string;
  ids: { client: number; clock: number }[];
}

/** Letters that no page has, to stand for inline nodes. */
const FIRST_NODE = 0xe000;

/** The id of a block, dead or alive, or of the one that it is a copy of. */
export function nameOf(block: Y.XmlElement): string | null {
  const id = lastAttribute(block, "id");
  return typeof id === "string" ? originalId(id) : null;
}

/** Text of a page and the text in code that stands for the same: a page link becomes its address. */
class Reader {
  private readonly nodes: string[] = [];

  /** The items of a block that `counts`. */
  read(block: Y.XmlElement, counts: (item: Y.Item) => boolean, asCode = false): Run {
    const run: Run = {
      id: nameOf(block),
      isCode: block.nodeName === "codeBlock",
      text: "",
      ids: [],
    };
    for (const written of everythingIn(block)) {
      if (!counts(written.item)) continue;
      const { client, clock } = written.item.id;
      const text = written.node ? this.textFor(written.node, asCode) : written.text;
      run.text += text;
      for (let at = 0; at < text.length; at++) {
        run.ids.push({ client, clock: written.node ? clock : clock + at });
      }
    }
    return run;
  }

  /** The same letter for nodes that say the same. */
  private textFor(node: Y.XmlElement, asCode: boolean): string {
    const attributes = lastAttributes(node);
    if (asCode) return inlineNodeAsText(node.nodeName, attributes);
    const name = JSON.stringify([node.nodeName, attributes]);
    if (!this.nodes.includes(name)) this.nodes.push(name);
    return String.fromCharCode(FIRST_NODE + this.nodes.indexOf(name));
  }
}

/** The length of what both texts end with. */
function commonEnd(one: string, other: string): number {
  const most = Math.min(one.length, other.length);
  let length = 0;
  while (length < most && one.at(-1 - length) === other.at(-1 - length)) length++;
  return length;
}

interface Match {
  old: Run;
  now: Run;
  from: number;
  to: number;
  len: number;
}

/** Where one text was written again as part of the other: all of it, or its end. */
function findCopy(old: Run, now: Run): Match | null {
  if (old.text === "" || now.text === "") return null;
  const [inNow, inOld] = [now.text.indexOf(old.text), old.text.indexOf(now.text)];
  if (inNow !== -1) return { old, now, from: 0, to: inNow, len: old.text.length };
  if (inOld !== -1) return { old, now, from: inOld, to: 0, len: now.text.length };
  const len = commonEnd(old.text, now.text);
  return len === 0
    ? null
    : { old, now, from: old.text.length - len, to: now.text.length - len, len };
}

const isContent = (item: Y.Item): boolean =>
  item.content instanceof Y.ContentString || inlineNodeIn(item) !== null;

/** The blocks and cells in which these characters or inline nodes are. */
function containersOf(items: readonly Y.Item[]): Set<Y.XmlElement> {
  const containers = new Set<Y.XmlElement>();
  for (const item of items) {
    const container = isContent(item) ? containerOf(item) : null;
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

/** The text and the inline nodes among what a set deletes. An inline node has the clock it begins at. */
export const contentIn = (transaction: Y.Transaction, set: DeleteSet): Span[] =>
  contentOf(deletedItems(transaction, set));

/** Copies are found by a part of what they were first typed as, in steps of so many characters. */
const STEP = 64;

/**
 * Remembers which text is a copy of which. Yjs cannot move text: splitting a block, joining or moving
 * it, or putting a page link into it deletes the text and writes it again. An undo or a redo that takes
 * a copy away has to leave another one, or put it back.
 */
export class Lineage {
  private readonly body: Y.XmlFragment;
  /** By client, and in the order of the clocks they were written under. */
  private readonly written = new Map<number, Copied[]>();
  /** Those that can still be alive, by where their root is. */
  private readonly copies = new Map<string, Copied[]>();

  constructor(body: Y.XmlFragment) {
    this.body = body;
  }

  /** `to` says the same as `from`, character by character. */
  add(from: Span, to: Span): void {
    for (const { span, root } of [...this.rootsOf(from)]) {
      const clock = to.clock + span.clock - from.clock;
      this.insert({ span: { client: to.client, clock, len: span.len }, root });
    }
  }

  private insert(copy: Copied): void {
    const { span, root } = copy;
    const written = this.written.get(span.client) ?? [];
    this.written.set(span.client, written);
    written.splice(
      firstNot(written, (one) => one.span.clock < span.clock),
      0,
      copy,
    );
    for (const key of stepsOf(root)) {
      const copies = this.copies.get(key) ?? [];
      this.copies.set(key, copies);
      copies.push(copy);
    }
  }

  /** What each part of a span was first typed as, which is itself if it is no copy. */
  *rootsOf(span: Span): Generator<Copied> {
    const written = this.written.get(span.client) ?? [];
    const end = span.clock + span.len;
    let next = span.clock;
    const itself = (to: number) => {
      const part = { client: span.client, clock: next, len: to - next };
      return { span: part, root: part };
    };
    const first = firstNot(written, (one) => one.span.clock + one.span.len <= span.clock);
    for (let at = first; at < written.length; at++) {
      const copy = written[at];
      const part = copy && common(copy.span, span);
      if (!part) break;
      if (part.clock > next) yield itself(part.clock);
      const clock = copy.root.clock + part.clock - copy.span.clock;
      yield { span: part, root: { client: copy.root.client, clock, len: part.len } };
      next = part.clock + part.len;
    }
    if (next < end) yield itself(end);
  }

  /** The parts of a root that are still on the page, as themselves or as a copy. */
  aliveOf(root: Span): SpanSet {
    const { doc } = this.body;
    const alive = new SpanSet([]);
    if (!doc) return alive;
    const liveIn = (span: Span) =>
      [...itemsIn(doc.store, span)].flatMap(({ struct, part }) => (struct.deleted ? [] : [part]));
    for (const part of liveIn(root)) alive.add(part);
    const dead = new Set<Copied>();
    for (const copy of new Set([...stepsOf(root)].flatMap((key) => this.copies.get(key) ?? []))) {
      const part = common(copy.root, root);
      if (!part) continue;
      const live = liveIn(ofRoot(copy, part));
      for (const { clock, len } of live) {
        alive.add({ ...part, clock: copy.root.clock + clock - copy.span.clock, len });
      }
      if (live.length === 0 && part.len === copy.root.len) dead.add(copy);
    }
    // What is dead stays dead, so nobody has to look at it again.
    if (dead.size > 0) this.forget(root, dead);
    return alive;
  }

  private forget(root: Span, dead: ReadonlySet<Copied>): void {
    for (const key of stepsOf(root)) {
      const left = this.copies.get(key)?.filter((copy) => !dead.has(copy));
      if (left) this.copies.set(key, left);
    }
  }

  /** Learns from a change made here. Must run in `afterTransaction`, while deleted text is known. */
  observe(transaction: Y.Transaction): Edit {
    const { doc, beforeState, deleteSet } = transaction;
    const from = beforeState.get(doc.clientID) ?? 0;
    const isNew = ({ id }: Y.Item) => id.client === doc.clientID && id.clock >= from;
    const structs = doc.store.clients.get(doc.clientID) ?? [];
    const first = firstNot(structs, ({ id }) => id.clock < from);
    const added = structs.slice(first).flatMap((one) => (one instanceof Y.Item ? [one] : []));
    if (added.length === 0 && deleteSet.clients.size === 0) return noEdit();
    const deleted = deletedItems(transaction, deleteSet).filter((item) => !isNew(item));
    const matches = this.findCopies(added, deleted, isNew, (item) =>
      Y.isDeleted(deleteSet, item.id),
    );
    const [source, target] = [new SpanSet([]), new SpanSet([])];
    for (const { from: old, to: now } of matches.flatMap(linksOf)) {
      this.add(old, now);
      source.add(old);
      target.add(now);
    }
    const [created, removed] = [this.blocksIn(added), this.blocksIn(deleted)];
    return {
      typed: contentOf(added).flatMap((span) => [...target.without(span)]),
      discarded: contentOf(deleted).flatMap((span) => [...source.without(span)]),
      created: new Set([...created].filter((id) => !removed.has(id))),
      removed: new Set([...removed].filter((id) => !created.has(id))),
    };
  }

  private blocksIn(items: readonly Y.Item[]): Set<string> {
    const ids = items.flatMap((item) => {
      const block = item.parent === this.body ? elementIn(item) : null;
      const id = block && nameOf(block);
      return id === null ? [] : [id];
    });
    return new Set(ids);
  }

  private findCopies(
    added: readonly Y.Item[],
    deleted: readonly Y.Item[],
    isNew: (item: Y.Item) => boolean,
    isDeleted: (item: Y.Item) => boolean,
  ): Match[] {
    const reader = new Reader();
    const wasThere = (item: Y.Item) => !isNew(item) && isDeleted(item);
    const old = new Map(
      [...containersOf(deleted)].map((block) => [reader.read(block, wasThere), block]),
    );
    if (old.size === 0) return [];
    const runs = [...old.keys()];
    const byText = new Map(runs.map((run) => [run.text, run]));
    const byId = new Map(runs.map((run) => [run.id, run]));
    // Only the first and the last block of a selection are deleted in part.
    const [first, last] = [runs[0], runs.at(-1)];
    return [...containersOf(added)].flatMap((block) => {
      const now = reader.read(block, isNew);
      const same = now.id === null ? undefined : byId.get(now.id);
      const source = same && old.get(same);
      const isConverted = same && source && same.isCode !== now.isCode;
      const matches = isConverted
        ? [findCopy(reader.read(source, wasThere, true), reader.read(block, isNew, true))]
        : [byText.get(now.text), same, first, last].map((run) => (run ? findCopy(run, now) : null));
      const found = matches.filter((match) => match !== null);
      return found.toSorted((a, b) => b.len - a.len).slice(0, 1);
    });
  }

  /** Learns what an undo has restored, from what it was to restore. */
  observeUndo(transaction: Y.Transaction, deletions: DeleteSet): void {
    for (const { id, length, redone } of deletedItems(transaction, deletions).filter(isContent)) {
      if (!redone) continue;
      const { client, clock } = redone;
      this.add({ client: id.client, clock: id.clock, len: length }, { client, clock, len: length });
    }
  }
}

const contentOf = (items: readonly Y.Item[]): Span[] =>
  items
    .filter(isContent)
    .map(({ id, length }) => ({ client: id.client, clock: id.clock, len: length }));

function* stepsOf({ client, clock, len }: Span): Generator<string> {
  for (let step = Math.floor(clock / STEP); step * STEP < clock + len; step++) {
    yield `${client}:${step}`;
  }
}

/** The characters of a match, in spans that go on in both texts. */
function linksOf({ old, now, from, to, len }: Match): { from: Span; to: Span }[] {
  const links: { from: Span; to: Span }[] = [];
  for (let index = 0; index < len; index++) {
    const [one, other] = [old.ids[from + index], now.ids[to + index]];
    if (!one || !other) break;
    const last = links.at(-1);
    if (last && follows(last.from, one) && follows(last.to, other)) {
      last.from.len += 1;
      last.to.len += 1;
    } else links.push({ from: { ...one, len: 1 }, to: { ...other, len: 1 } });
  }
  return links;
}

const follows = ({ client, clock, len }: Span, next: { client: number; clock: number }): boolean =>
  next.client === client && next.clock === clock + len;
