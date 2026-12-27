import * as Y from "yjs";

import type { ClockRange } from "../collab/rescue";

/** How long own changes are collected after one has gone, to go as one update. */
export const COLLECT_MS = 40;
/** How many ranges a frame may name as put back. */
export const MAX_RESCUE_RANGES = 1024;
/**
 * A merged update is kept under this size. The server takes eight times as much in one update, and a
 * person who typed for an hour without a connection must not come back with one that is refused.
 */
const PART_BYTES = 1 << 20;

/** A change of this page view, as the document reported it, and what it put back. */
interface Change {
  update: Uint8Array;
  rescue: readonly ClockRange[];
}

interface Entry extends Change {
  /** On the socket that is open, or `null` when it has not gone out on it. */
  number: number | null;
  /** When the oldest change in it was made. */
  since: number;
  /** How many changes it was made of. */
  changes: number;
}

export interface Outgoing extends Change {
  number: number;
}

function sameBytes(a: Uint8Array, b: Uint8Array): boolean {
  return a.length === b.length && a.every((byte, at) => byte === b[at]);
}

/** The changes that follow each other and fit into one update. */
function parts(changes: readonly Change[]): Change[][] {
  const groups: Change[][] = [];
  let bytes = 0;
  let ranges = 0;
  for (const change of changes) {
    const group = groups.at(-1);
    bytes += change.update.length;
    ranges += change.rescue.length;
    if (group === undefined || bytes > PART_BYTES || ranges > MAX_RESCUE_RANGES) {
      groups.push([change]);
      bytes = change.update.length;
      ranges = change.rescue.length;
    } else {
      group.push(change);
    }
  }
  return groups;
}

/**
 * This page view's own changes that the server has not stored yet, in the order they were made, as
 * the bytes the editor made. Nothing of anybody else is ever in it, and nothing is made from the state
 * of the document: the server takes every deletion an update names as one its author has seen.
 *
 * It has no clock and no socket. Whoever uses it says what time it is, by a clock that only goes
 * forward, and sends what `take` returns.
 */
export class Unsettled {
  /** Changes of the last moments, not merged yet. */
  private recent: Change[] = [];
  private recentSince: number | null = null;
  /** Named by the guard, and brought by the change that comes next. */
  private rescued: ClockRange[] = [];
  private entries: Entry[] = [];
  /** How many updates went out on the open socket. */
  private sent = 0;
  /** The number of the first update that the open socket did not take. */
  private refusedFrom: number | null = null;
  private lastSealed = Number.NEGATIVE_INFINITY;

  get isEmpty(): boolean {
    return this.recent.length === 0 && this.entries.length === 0;
  }

  /** How many changes, as the document reported them, are not stored. */
  get changes(): number {
    return this.entries.reduce((sum, { changes }) => sum + changes, this.recent.length);
  }

  /** Whether the open socket takes no update any more. */
  get isFrozen(): boolean {
    return this.refusedFrom !== null;
  }

  /** When the oldest change that is not stored was made. */
  get since(): number | null {
    return this.entries[0]?.since ?? this.recentSince;
  }

  /** When the collected changes are to go: at once after a pause, else 40 ms after the last ones. */
  get dueAt(): number | null {
    if (this.recentSince === null) return null;
    return Math.max(this.recentSince, this.lastSealed + COLLECT_MS);
  }

  /** The guard has put back text of this page view. The change that follows brings it. */
  putBack(clocks: readonly ClockRange[]): void {
    this.rescued.push(...clocks.filter(([, length]) => length > 0));
  }

  /** A change this page view made itself, repairs of the guard included. */
  edit(update: Uint8Array, now: number): void {
    // More ranges than a frame holds: the server then puts the rest back itself, a second time.
    this.recent.push({ update, rescue: this.rescued.slice(0, MAX_RESCUE_RANGES) });
    this.rescued = [];
    this.recentSince ??= now;
  }

  /** Makes updates of what was collected. They wait for `take`. */
  seal(now: number): void {
    const since = this.recentSince;
    if (since === null) return;
    for (const part of parts(this.recent)) {
      this.entries.push({
        update: Y.mergeUpdates(part.map(({ update }) => update)),
        rescue: part.flatMap(({ rescue }) => rescue),
        number: null,
        since,
        changes: part.length,
      });
    }
    this.recent = [];
    this.recentSince = null;
    this.lastSealed = now;
  }

  /** What has to go out on the open socket now, in this order, with the number each gets there. */
  take(): Outgoing[] {
    if (this.isFrozen) return [];
    const out: Outgoing[] = [];
    for (const entry of this.entries) {
      if (entry.number !== null) continue;
      this.sent += 1;
      entry.number = this.sent;
      out.push({ update: entry.update, rescue: entry.rescue, number: entry.number });
    }
    return out;
  }

  /**
   * The first `count` updates of the open socket are stored. It never passes one that was not taken:
   * what comes after a refusal stays, whatever is said later.
   */
  received(count: number): void {
    const last = this.refusedFrom === null ? count : Math.min(count, this.refusedFrom - 1);
    const stored = ({ number }: Entry) => number !== null && number <= last;
    while (this.entries[0] !== undefined && stored(this.entries[0])) this.entries.shift();
  }

  /**
   * What the server has stored already, as a catch-up shows it: entries of its log come back byte
   * for byte as they were sent. One of them that is still on this list was stored and its
   * confirmation lost, and must not go a second time: the server may refuse it by now, and the page
   * would say of stored text that it was not saved.
   */
  dropStored(stored: readonly Uint8Array[]): void {
    if (this.entries.length === 0 || stored.length === 0) return;
    const isStored = ({ update }: Entry) => stored.some((one) => sameBytes(one, update));
    this.entries = this.entries.filter((entry) => !isStored(entry));
  }

  /**
   * The same when the server sent its whole document, of which only the clocks are known: an update
   * that only adds, all of it below what the server has of that client, is stored. One that deletes
   * goes again, since no clock says whether a deletion arrived.
   */
  dropCovered(has: ReadonlyMap<number, number>): void {
    const isCovered = ({ update }: Entry) => {
      const { to } = Y.parseUpdateMeta(update);
      const adds = [...to].every(([client, clock]) => clock <= (has.get(client) ?? 0));
      return adds && to.size > 0 && Y.decodeUpdate(update).ds.clients.size === 0;
    };
    this.entries = this.entries.filter((entry) => !isCovered(entry));
  }

  /** The open socket takes no update from number `first` on. Only a new one starts again. */
  refused(first: number): void {
    this.refusedFrom = Math.min(first, this.refusedFrom ?? first);
  }

  /** A new socket: nothing has gone out on it, and numbers begin at one. */
  rejoin(): void {
    this.sent = 0;
    this.refusedFrom = null;
    for (const entry of this.entries) entry.number = null;
  }

  /** Every change that is not stored, oldest first. */
  updates(): Uint8Array[] {
    return [...this.entries, ...this.recent].map(({ update }) => update);
  }

  /** Where the content begins that `client` wrote and the server may not have. */
  firstClock(client: number): number | null {
    for (const update of this.updates()) {
      const clock = Y.parseUpdateMeta(update).from.get(client);
      if (clock !== undefined) return clock;
    }
    return null;
  }

  /** The document these changes belong to is given up. Call it only after they were offered. */
  clear(): void {
    this.recent = [];
    this.recentSince = null;
    this.rescued = [];
    this.entries = [];
    this.rejoin();
  }
}
