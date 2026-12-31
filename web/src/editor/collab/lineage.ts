import * as Y from "yjs";

import { deletedItems, isAddedBy, isAlive, isContent } from "./changes";
import type { DeleteSet } from "./lostContent";
import { common, firstNot, itemsIn, type Span, SpanSet } from "./spans";

/** Characters that were written again, with those they were first typed as. As long as each other. */
export interface Copied {
  span: Span;
  root: Span;
}

/** The part of a copy that belongs to `part` of its root. */
export const ofRoot = ({ span, root }: Copied, part: Span): Span => ({
  client: span.client,
  clock: span.clock + part.clock - root.clock,
  len: part.len,
});

const isOriginal = ({ span, root }: Copied): boolean =>
  span.client === root.client && span.clock === root.clock;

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

  private learner: ((from: Span, to: Span) => void) | null = null;

  constructor(body: Y.XmlFragment) {
    this.body = body;
  }

  /** The parts of a text that are not known to be a copy of anything. */
  newIn(spans: readonly Span[]): Span[] {
    const all = spans.flatMap((span) => [...this.rootsOf(span)]);
    return all.filter(isOriginal).map(({ span }) => span);
  }

  /** Whether none of it is known to be one. */
  isNew(spans: readonly Span[]): boolean {
    return spans.every((span) => [...this.rootsOf(span)].every(isOriginal));
  }

  /** Tells somebody all that is known here, and from now on whatever is learnt, before it is. */
  tell(learner: (from: Span, to: Span) => void): void {
    for (const written of this.written.values()) {
      for (const { root, span } of written) learner(root, span);
    }
    this.learner = learner;
  }

  /** `to` says the same as `from`, character by character. */
  add(from: Span, to: Span): void {
    this.learner?.(from, to);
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

  /**
   * The parts of a root that are on the page, as themselves or as a copy. `isThere` can say what was on
   * it at another time.
   */
  aliveOf(root: Span, isThere = isAlive): SpanSet {
    const { doc } = this.body;
    const alive = new SpanSet([]);
    if (!doc) return alive;
    const liveIn = (span: Span) =>
      [...itemsIn(doc.store, span)].flatMap(({ struct, part }) => (isThere(struct) ? [part] : []));
    for (const part of liveIn(root)) alive.add(part);
    const dead = new Set<Copied>();
    for (const copy of new Set([...stepsOf(root)].flatMap((key) => this.copies.get(key) ?? []))) {
      const part = common(copy.root, root);
      if (!part) continue;
      const live = liveIn(ofRoot(copy, part));
      for (const { clock, len } of live) {
        alive.add({ ...part, clock: copy.root.clock + clock - copy.span.clock, len });
      }
      const isWhole = part.len === copy.root.len;
      if (isThere === isAlive && live.length === 0 && isWhole) dead.add(copy);
    }
    // What is dead stays dead, so nobody has to look at it again.
    if (dead.size > 0) this.forget(root, dead);
    return alive;
  }

  /**
   * All places of these letters on the page, as themselves or as copies. One that this document has
   * never heard of, as it was typed into another one, is nowhere. `isTwice`: some of them are there twice, as
   * when somebody brings back a line that another one has divided meanwhile.
   */
  liveOf(letters: readonly Span[]): { places: SpanSet; isTwice: boolean } {
    const places = new SpanSet([]);
    const roots = new SpanSet([]);
    let isTwice = false;
    const { doc } = this.body;
    if (!doc) return { places, isTwice };
    const known = letters.flatMap((one) => knownPart(doc, one));
    for (const { root } of known.flatMap((one) => [...this.rootsOf(one)])) {
      for (const { span, root: own } of this.livingOf(doc, root)) {
        isTwice ||= roots.has(own);
        roots.add(own);
        places.add(span);
      }
    }
    return { places, isTwice };
  }

  /** What is on the page of a root, as itself and as each of its copies. */
  private *livingOf(doc: Y.Doc, root: Span): Generator<Copied> {
    const copies = [...stepsOf(root)].flatMap((key) => this.copies.get(key) ?? []);
    for (const copy of new Set([{ span: root, root }, ...copies])) {
      const part = common(copy.root, root);
      if (!part) continue;
      for (const { struct, part: span } of itemsIn(doc.store, ofRoot(copy, part))) {
        const clock = span.clock + copy.root.clock - copy.span.clock;
        if (isAlive(struct)) yield { span, root: { ...span, client: copy.root.client, clock } };
      }
    }
  }

  /** Where this letter is on the page: itself first, and then its copies. */
  placesOf(id: Y.ID): Y.ID[] {
    const letter = { client: id.client, clock: id.clock, len: 1 };
    const { doc } = this.body;
    if (!doc || Y.getState(doc.store, id.client) <= id.clock) return [];
    const isThere = (one: Span) =>
      [...itemsIn(doc.store, one)].some(({ struct }) => isAlive(struct));
    const places = [...this.rootsOf(letter)].flatMap(({ root }) => {
      const copies = [...stepsOf(root)].flatMap((key) => this.copies.get(key) ?? []);
      const own = copies.flatMap((copy) => (common(copy.root, root) ? [ofRoot(copy, root)] : []));
      return [letter, root, ...own];
    });
    const known = new SpanSet([]);
    return places.flatMap((one) => {
      if (known.has(one) || !isThere(one)) return [];
      known.add(one);
      return [Y.createID(one.client, one.clock)];
    });
  }

  /** The parts of these spans of which the page has nothing, not even a copy. */
  missingOf(spans: readonly Span[], isThere = isAlive): Copied[] {
    return spans.flatMap((span) =>
      [...this.rootsOf(span)].flatMap((copy) =>
        [...this.aliveOf(copy.root, isThere).without(copy.root)].map((root) => ({
          span: ofRoot(copy, root),
          root,
        })),
      ),
    );
  }

  private forget(root: Span, dead: ReadonlySet<Copied>): void {
    for (const key of stepsOf(root)) {
      const left = this.copies.get(key)?.filter((copy) => !dead.has(copy));
      if (left) this.copies.set(key, left);
    }
  }

  /** Learns what an undo has restored, from what it was to restore. */
  observeUndo(transaction: Y.Transaction, deletions: DeleteSet): void {
    for (const item of deletedItems(transaction, deletions)) {
      const { id, length, redone } = item;
      if (!redone || !isAddedBy(transaction, redone) || !isContent(item)) continue;
      const { client, clock } = redone;
      this.add({ client: id.client, clock: id.clock, len: length }, { client, clock, len: length });
    }
  }
}

/** The part of some letters that a document has heard of, if there is one. */
function knownPart(doc: Y.Doc, span: Span): Span[] {
  const len = Math.min(span.len, Y.getState(doc.store, span.client) - span.clock);
  return len > 0 ? [{ ...span, len }] : [];
}

/** What parts of the page were first typed as. */
export const rootsOf = (lineage: Lineage, spans: readonly Span[]): Span[] =>
  spans.flatMap((span) => Array.from(lineage.rootsOf(span), ({ root }) => root));

function* stepsOf({ client, clock, len }: Span): Generator<string> {
  for (let step = Math.floor(clock / STEP); step * STEP < clock + len; step++) {
    yield `${client}:${step}`;
  }
}
