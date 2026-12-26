import * as Y from "yjs";

import type { DeleteSet } from "../../collab/lostContent";
import type { ClockRange } from "../../collab/rescue";
import type { Excused } from "../oracle";
import { TRACKED } from "../trace";
import type { Join, Point, ToBrowser } from "./messages";
import { Notes } from "./notes";
import {
  applyWatching,
  correct,
  type Placed,
  putBack,
  textOf,
  type Typed,
  type Unseen,
} from "./unseen";

interface Entry {
  update: Uint8Array;
  epoch: number;
  /** `null` for the server itself. */
  author: Peer | null;
}

type Document = Extract<ToBrowser, { type: "document" }>;

/** One socket, as the server sees it. */
export interface Peer {
  readonly clientId: number;
  readonly send: (message: ToBrowser) => void;
  /** Entries up to here are on their way to it. */
  heard: number;
  taken: number;
  /** Updates taken and not confirmed, each with the entry that has to be stored first. */
  unconfirmed: { number: number; needs: number }[];
  /** A difference that waits until everything in it is stored. */
  document: Document | null;
}

/** Yjs prefers the lower id in some cases and the higher one in others, so the server gets either. */
const SERVER_CLIENTS = { low: 100, high: 900_000 };

/**
 * The text that an update adds and the server did not have, and the page links in it that are on the
 * page afterwards. Text that the same update deletes again counts: its author got it back, and did not
 * want it.
 */
function newContent(update: Uint8Array, stateVector: Uint8Array, deleted: DeleteSet) {
  const known = Y.decodeStateVector(stateVector);
  const added: Typed[] = [];
  const values: unknown[] = [];
  for (const struct of Y.decodeUpdate(update).structs) {
    if (!(struct instanceof Y.Item)) continue;
    const { id, content } = struct;
    const from = Math.max((known.get(id.client) ?? 0) - id.clock, 0);
    if (content instanceof Y.ContentString) {
      const units = content.str.split("").map((unit, at) => ({ clock: id.clock + at, unit }));
      added.push(...units.slice(from));
    }
    const isOnPage = from === 0 && !Y.isDeleted(deleted, id);
    if (content instanceof Y.ContentAny && isOnPage) values.push(content.arr);
  }
  return { added, links: JSON.stringify(values) };
}

/** The server's side of one page: nobody hears of an edit before it is stored. */
export class Room {
  private doc = new Y.Doc();
  private readonly log: Entry[] = [];
  private readonly page: Uint8Array;
  private readonly rank: keyof typeof SERVER_CLIENTS;
  private readonly peers = new Set<Peer>();
  private readonly notes = new Notes();
  private stored = 0;
  /** Entries up to here were cleaned away. The last of them is still known by its number. */
  private floor = 0;
  private epoch = 1;
  /** Page links that only the page of their author would put back, until it does. */
  private links: { client: number; char: string }[] = [];
  /**
   * Client ids of pages that will never come back, or that got a document. That names all that is
   * dead, their own text too, so they cannot tell what somebody deleted without having seen it.
   */
  private readonly uninformed = new Set<number>();
  /** What was put back since the page was opened here. */
  private placed: Placed[] = [];
  /** All text that was ever put back here, without its marks. */
  private plain = "";

  constructor(page: Uint8Array, rank: keyof typeof SERVER_CLIENTS = "high") {
    this.page = page;
    this.rank = rank;
    this.load();
  }

  private load(): void {
    this.doc.destroy();
    // Deleted text has to stay readable, in case more of it arrives.
    this.doc = new Y.Doc({ gc: false });
    this.doc.clientID = SERVER_CLIENTS[this.rank] + this.epoch;
    for (const update of [this.page, ...this.log.map((entry) => entry.update)]) {
      Y.applyUpdate(this.doc, update);
    }
  }

  private pointAt(seq: number): Point {
    return { seq, epoch: this.log[seq - 1]?.epoch ?? 0 };
  }

  private historyOf(point: Point | null): Document["history"] {
    if (!point) return "known";
    if (point.seq < this.floor) return "cleaned";
    const isSame = point.seq <= this.stored && this.pointAt(point.seq).epoch === point.epoch;
    return isSame ? "known" : "restored";
  }

  join({ clientId, point, stateVector }: Join, send: Peer["send"]): Peer {
    const history = this.historyOf(point);
    const peer: Peer = {
      clientId,
      send,
      heard: point?.seq ?? 0,
      taken: 0,
      unconfirmed: [],
      document: null,
    };
    this.peers.add(peer);
    if (point && history === "known") {
      this.sendLog(peer, 0);
      send({ type: "ready" });
    } else {
      peer.document = {
        type: "document",
        history,
        point: { seq: this.log.length, epoch: 0 },
        stateVector: Y.encodeStateVector(this.doc),
        update: Y.encodeStateAsUpdate(this.doc, stateVector),
      };
      this.sendDocument(peer);
    }
    return peer;
  }

  leave(peer: Peer): void {
    this.peers.delete(peer);
    this.takeOver(({ client }) => client === peer.clientId);
  }

  /**
   * `putBack` is what the browser said before the update. False when that is refused: it holds content
   * under somebody else's client id.
   */
  receive(peer: Peer, update: Uint8Array, putBack: readonly ClockRange[]): boolean {
    const { structs } = Y.decodeUpdate(update);
    if (structs.some(({ id }) => id.client !== peer.clientId)) return false;
    const before = Y.encodeStateVector(this.doc);
    const { ds } = Y.decodeUpdate(update);
    const { unseen, deleted } = this.recording(peer, () => applyWatching(this.doc, update), update);
    const { pendingStructs, pendingDs } = this.doc.store;
    if (pendingStructs || pendingDs) throw new Error("An honest update waits for another one");
    this.notes.passTime();
    const { added, links } = newContent(update, before, deleted);
    for (const one of unseen) this.handle(one);
    const isErased = (client: number, clock: number) => Y.isDeleted(ds, Y.createID(client, clock));
    this.notes.erase(isErased, this.log.length);
    this.placed = this.placed.map((one) =>
      this.recording(null, () => this.doc.transact(() => correct(this.doc, one, isErased))),
    );
    this.notes.settle(peer.clientId, putBack, added, this.log.length);
    this.links = this.links.filter(
      ({ client, char }) => client !== peer.clientId || !links.includes(char),
    );
    this.takeOver(({ patience }) => patience <= 0);
    peer.taken += 1;
    // What brings nothing new repeats something that may itself not be stored yet.
    peer.unconfirmed.push({ number: peer.taken, needs: this.log.length });
    return true;
  }

  /**
   * Adds what the change did to the log. Yjs removes formats that mark nothing any more, in a change
   * of its own. Everybody needs that one too: whoever sends the same later sends nothing new.
   */
  private recording<T>(author: Peer | null, change: () => T, update?: Uint8Array): T {
    const record = (bytes: Uint8Array, _origin: unknown, _doc: Y.Doc, tr: Y.Transaction) => {
      const entry = tr.local
        ? { update: bytes, author: null }
        : { update: update ?? bytes, author };
      this.log.push({ ...entry, epoch: this.epoch });
    };
    this.doc.on("update", record);
    const result = change();
    this.doc.off("update", record);
    return result;
  }

  private handle(unseen: Unseen): void {
    for (const [char] of unseen.links.matchAll(TRACKED)) {
      this.links.push({ client: unseen.client, char });
    }
    if (unseen.units.length === 0) return;
    const isOpen = [...this.peers].some(({ clientId }) => clientId === unseen.client);
    if (isOpen) this.notes.add(unseen, this.log.length);
    else this.putBack([unseen]);
  }

  /** A page was closed for good. */
  retire(client: number): void {
    this.uninformed.add(client);
  }

  get excused(): Excused {
    const links = this.links.filter(({ client }) => this.uninformed.has(client));
    return { links: links.map(({ char }) => char).join(""), plain: this.plain };
  }

  /** Whether text still waits for the page of its author. */
  get isWaiting(): boolean {
    return !this.notes.isEmpty();
  }

  private takeOver(when: Parameters<Notes["takeOver"]>[1]): void {
    this.putBack(this.notes.takeOver(this.log.length + 1, when));
  }

  /** The pages had their time. */
  endPatience(): void {
    this.takeOver(() => true);
  }

  /**
   * Puts back what waits for pages that are not there, or cannot know of it, or saw the same text put
   * back already. That can go again when the server hears that its author had written it anew.
   */
  helpTheAbsent(): void {
    const open = new Set([...this.peers].map(({ clientId }) => clientId));
    this.takeOver(
      ({ client, units }) =>
        !open.has(client) ||
        this.uninformed.has(client) ||
        units.every(({ unit }) => this.plain.includes(unit)),
    );
  }

  private putBack(texts: readonly Unseen[]): void {
    for (const text of texts) {
      this.plain += textOf(text);
      const write = () => this.doc.transact(() => putBack(this.doc, text));
      this.placed.push(this.recording(null, write));
    }
  }

  private sendDocument(peer: Peer): void {
    const { document } = peer;
    if (!document || document.point.seq > this.stored) return;
    peer.document = null;
    peer.heard = document.point.seq;
    this.uninformed.add(peer.clientId);
    peer.send({ ...document, point: this.pointAt(document.point.seq) });
    peer.send({ type: "ready" });
  }

  private sendLog(peer: Peer, received: number): void {
    const entries = this.log.slice(peer.heard, this.stored);
    peer.heard = this.stored;
    // A socket does not get back what came from it. After a new Join, everything counts as new.
    const updates = entries.flatMap(({ author, update }) => (author === peer ? [] : [update]));
    peer.send({ type: "log", point: this.pointAt(this.stored), received, updates });
  }

  /** Stores everything. Afterwards, and only then, everybody hears of it. */
  save(): void {
    this.stored = this.log.length;
    for (const peer of this.peers) {
      this.sendDocument(peer);
      if (peer.document) continue;
      const confirmed = peer.unconfirmed.filter(({ needs }) => needs <= this.stored);
      peer.unconfirmed = peer.unconfirmed.slice(confirmed.length);
      const received = confirmed.at(-1)?.number ?? 0;
      if (received > 0 || peer.heard < this.stored) this.sendLog(peer, received);
    }
  }

  /** The database is replaced by a backup from when only the first `entries` were stored. */
  restoreBackup(entries: number): void {
    this.stored = entries;
    this.crash();
  }

  /** The server dies and starts again: only what is stored is left, and nobody is connected. */
  crash(): void {
    this.log.length = this.stored;
    this.epoch += 1;
    this.peers.clear();
    this.notes.crash(this.stored);
    this.placed = [];
    this.load();
  }

  /** Cleans the log. Whoever missed something of it gets a document instead. */
  clean(): void {
    this.floor = this.stored;
  }
}
