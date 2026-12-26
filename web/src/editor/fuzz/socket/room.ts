import * as Y from "yjs";

import type { Join, Point, ToBrowser } from "./messages";
import { Notes } from "./notes";
import { applyWatching, putBack, type Unseen } from "./unseen";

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

const FIRST_SERVER_CLIENT = 900_000;

/** The text an update adds that was not in the document before. */
function newText(update: Uint8Array, stateVector: Uint8Array): string {
  const known = Y.decodeStateVector(stateVector);
  return Y.decodeUpdate(update)
    .structs.map((struct) =>
      struct instanceof Y.Item &&
      struct.content instanceof Y.ContentString &&
      struct.id.clock >= (known.get(struct.id.client) ?? 0)
        ? struct.content.str
        : "",
    )
    .join("");
}

/** The server's side of one page: nobody hears of an edit before it is stored. */
export class Room {
  private doc = new Y.Doc();
  private readonly log: Entry[] = [];
  private readonly page: Uint8Array;
  private readonly peers = new Set<Peer>();
  private readonly notes = new Notes();
  private stored = 0;
  /** Entries up to here were cleaned away. The last of them is still known by its number. */
  private floor = 0;
  private epoch = 1;
  /** Page links in text that only the browser of its author would put back with them. */
  leftOut = "";

  constructor(page: Uint8Array) {
    this.page = page;
    this.load();
  }

  private load(): void {
    this.doc.destroy();
    // Deleted text has to stay readable, in case more of it arrives.
    this.doc = new Y.Doc({ gc: false });
    this.doc.clientID = FIRST_SERVER_CLIENT + this.epoch;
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
    this.takeOver((client) => client === peer.clientId);
  }

  /** False when the update is refused: it holds content under somebody else's client id. */
  receive(peer: Peer, update: Uint8Array): boolean {
    const { structs } = Y.decodeUpdate(update);
    if (structs.some(({ id }) => id.client !== peer.clientId)) return false;
    const added = newText(update, Y.encodeStateVector(this.doc));
    const unseen = this.recording(peer, () => applyWatching(this.doc, update), update);
    const { pendingStructs, pendingDs } = this.doc.store;
    if (pendingStructs || pendingDs) throw new Error("An honest update waits for another one");
    this.notes.settle(peer.clientId, added, this.log.length);
    this.notes.passTime();
    for (const text of unseen) this.handle(text);
    this.takeOver((_client, patience) => patience <= 0);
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

  private handle(text: Unseen): void {
    this.leftOut += text.leftOut;
    if (text.text === "") return;
    const isOpen = [...this.peers].some(({ clientId }) => clientId === text.client);
    if (isOpen) this.notes.add(text, this.log.length);
    else this.putBack([text]);
  }

  private takeOver(when: Parameters<Notes["takeOver"]>[1]): void {
    this.putBack(this.notes.takeOver(this.log.length + 1, when));
  }

  /** The browsers had their time. */
  endPatience(): void {
    this.takeOver(() => true);
  }

  private putBack(texts: readonly Unseen[]): void {
    for (const text of texts) {
      this.recording(null, () => this.doc.transact(() => putBack(this.doc, text)));
    }
  }

  private sendDocument(peer: Peer): void {
    const { document } = peer;
    if (!document || document.point.seq > this.stored) return;
    peer.document = null;
    peer.heard = document.point.seq;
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
    this.load();
  }

  /** Cleans the log. Whoever missed something of it gets a document instead. */
  clean(): void {
    this.floor = this.stored;
  }
}
