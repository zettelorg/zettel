import * as Y from "yjs";

import type { DeleteSet } from "./lostContent";

/** Characters that were written one after the other, by the clocks of the client who did. */
export interface Span {
  client: number;
  clock: number;
  len: number;
}

const endOf = ({ clock, len }: Pick<Span, "clock" | "len">): number => clock + len;

/** What two spans have in common. */
export function common(one: Span, other: Span): Span | null {
  const clock = Math.max(one.clock, other.clock);
  const len = Math.min(endOf(one), endOf(other)) - clock;
  return one.client === other.client && len > 0 ? { client: one.client, clock, len } : null;
}

/** The first in a sorted list for which `isBehind` no longer holds. */
export function firstNot<T>(sorted: readonly T[], isBehind: (one: T) => boolean): number {
  let [low, high] = [0, sorted.length];
  while (low < high) {
    const middle = (low + high) >> 1;
    const one = sorted[middle];
    if (one !== undefined && isBehind(one)) low = middle + 1;
    else high = middle;
  }
  return low;
}

export const spansOf = ({ clients }: DeleteSet): Span[] =>
  Array.from(clients).flatMap(([client, ranges]) =>
    ranges.map(({ clock, len }) => ({ client, clock, len })),
  );

/** Characters, of which any can be looked up at once however many there are. */
export class SpanSet {
  /** Sorted, and with a gap between any two. */
  private readonly clients = new Map<number, Span[]>();

  constructor(spans: readonly Span[]) {
    for (const span of spans.toSorted((a, b) => a.clock - b.clock)) this.add(span);
  }

  /** Cheap when it is added behind the others of its client. */
  add(span: Span): void {
    const spans = this.clients.get(span.client) ?? [];
    this.clients.set(span.client, spans);
    const from = firstNot(spans, (one) => endOf(one) < span.clock);
    const to = firstNot(spans, (one) => one.clock <= endOf(span));
    const touched = spans.slice(from, to);
    const clock = Math.min(span.clock, touched[0]?.clock ?? Infinity);
    const end = Math.max(endOf(span), ...touched.slice(-1).map(endOf));
    spans.splice(from, to - from, { client: span.client, clock, len: end - clock });
  }

  /** All that is in the set. */
  spans(): Span[] {
    return [...this.clients.values()].flat();
  }

  /** The parts of the span that are in the set. */
  *within(span: Span): Generator<Span> {
    const spans = this.clients.get(span.client) ?? [];
    for (let at = firstNot(spans, (one) => endOf(one) <= span.clock); at < spans.length; at++) {
      const found = spans[at];
      const part = found && common(found, span);
      if (!part) return;
      yield part;
    }
  }

  has(span: Span): boolean {
    return this.within(span).next().done !== true;
  }

  /** Whether all of the span is in the set. */
  covers(span: Span): boolean {
    return this.without(span).next().done === true;
  }

  /** The parts that are not. */
  *without(span: Span): Generator<Span> {
    let next = span.clock;
    for (const { clock, len } of this.within(span)) {
      if (clock > next) yield { client: span.client, clock: next, len: clock - next };
      next = clock + len;
    }
    if (next < endOf(span)) yield { client: span.client, clock: next, len: endOf(span) - next };
  }

  toDeleteSet(): DeleteSet {
    const set = Y.createDeleteSet();
    for (const [client, spans] of this.clients) {
      if (spans.length === 0) continue;
      set.clients.set(
        client,
        spans.map(({ clock, len }) => ({ clock, len })),
      );
    }
    return set;
  }
}

/** Text that was written again: where it was, and where it is. */
export interface Link {
  from: Span;
  to: Span;
}

/** What two lists of the same things have in common, however each of them is divided. */
export function* sideBySide<One extends { len: number }, Other extends { len: number }>(
  ones: readonly One[],
  others: readonly Other[],
): Generator<{ one: One; at: number; other: Other; otherAt: number; len: number }> {
  let [index, at] = [0, 0];
  for (const other of others) {
    for (let otherAt = 0; otherAt < other.len;) {
      const one = ones[index];
      if (!one) return;
      const len = Math.min(one.len - at, other.len - otherAt);
      yield { one, at, other, otherAt, len };
      otherAt += len;
      at += len;
      if (at === one.len) [index, at] = [index + 1, 0];
    }
  }
}

/** A part of a span, counted from its beginning. */
export const partOf = ({ client, clock }: Span, at: number, len: number): Span => ({
  client,
  clock: clock + at,
  len,
});

/** The last `len` characters of a text. */
export function lastOf(spans: readonly Span[], len: number): Span[] {
  let left = len;
  const last = spans.toReversed().flatMap((span) => {
    const size = Math.min(left, span.len);
    left -= size;
    return size > 0 ? [partOf(span, span.len - size, size)] : [];
  });
  return last.toReversed();
}

/** The links from one text to a copy of it, whichever parts each of them is in. */
export const linksTo = (old: readonly Span[], now: readonly Span[]): Link[] =>
  Array.from(sideBySide(old, now), ({ one, at, other, otherAt, len }) => ({
    from: partOf(one, at, len),
    to: partOf(other, otherAt, len),
  }));

/** The parts of a span by the Yjs items they are in. */
export function* itemsIn(store: Y.Doc["store"], { client, clock, len }: Span) {
  for (let next = clock; next < clock + len;) {
    const struct = Y.getItem(store, Y.createID(client, next));
    const size = Math.min(clock + len, struct.id.clock + struct.length) - next;
    yield { struct, part: { client, clock: next, len: size } };
    next += size;
  }
}
