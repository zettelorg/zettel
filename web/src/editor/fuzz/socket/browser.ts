import * as Y from "yjs";

import type { ClockRange } from "../../collab/rescue";
import type { Client } from "../client";
import type { Join, Point, ToBrowser, ToServer } from "./messages";

interface Unsettled {
  update: Uint8Array;
  putBack: readonly ClockRange[];
  /** How many edits it was made of. */
  edits: number;
  /** On this socket. */
  number: number | null;
}

/** The browser's side of the socket: what it still has to send, and when it may. */
export class Browser {
  private readonly client: Client;
  /** Edits of the last moments, not merged yet, and what they put back. */
  private recent: Uint8Array[] = [];
  private putBack: ClockRange[] = [];
  /** Own updates that are not stored yet, in order. */
  private unsettled: Unsettled[] = [];
  private point: Point | null = { seq: 0, epoch: 0 };
  private sent = 0;
  private send: ((message: ToServer) => void) | null = null;
  private isReady = false;
  /** The server was put back to an older state, so what is here must not be sent to it. */
  isRestored = false;

  constructor(client: Client) {
    this.client = client;
    client.onOpen(() => {
      client.guard.onPutBack((putBack) => {
        this.putBack.push(...putBack.flatMap(({ clocks }) => clocks));
      });
    });
  }

  get clientId(): number {
    return this.client.doc.clientID;
  }

  get isSaved(): boolean {
    return this.recent.length === 0 && this.unsettled.length === 0;
  }

  edit(update: Uint8Array): void {
    this.recent.push(update);
  }

  /**
   * Merges the edits of a short while into one update, and sends it if it can. Not in the middle of a
   * word that is composed: nobody else needs its reading, and they could move or copy it.
   */
  flush(): void {
    this.client.gate.whenIdle(() => this.sendRecent());
  }

  private sendRecent(): void {
    if (this.recent.length === 0) return;
    const update = Y.mergeUpdates(this.recent);
    this.unsettled.push({ update, putBack: this.putBack, edits: this.recent.length, number: null });
    this.recent = [];
    this.putBack = [];
    this.sendUnsettled();
  }

  connect(send: (message: ToServer) => void): void {
    this.send = send;
    const { doc } = this.client;
    const join: Join = {
      type: "join",
      clientId: doc.clientID,
      point: this.point,
      stateVector: Y.encodeStateVector(doc),
    };
    send(join);
  }

  disconnect(): void {
    this.send = null;
    this.isReady = false;
    this.sent = 0;
    this.unsettled = this.unsettled.map((own) => ({ ...own, number: null }));
  }

  /**
   * The page is loaded again: the same person, with another client id and nothing they typed before
   * counted as their own.
   */
  reload(clientId: number): void {
    if (!this.isSaved) throw new Error("Unsaved edits would be gone");
    this.client.reload(clientId);
    this.point = null;
  }

  private sendUnsettled(): void {
    if (!this.send || !this.isReady) return;
    for (const own of this.unsettled) {
      if (own.number !== null) continue;
      this.sent += 1;
      own.number = this.sent;
      if (own.putBack.length > 0) this.send({ type: "putBack", clocks: own.putBack });
      this.send({ type: "update", update: own.update });
    }
  }

  receive(message: ToBrowser): void {
    this.client.gate.whenIdle(() => this.take(message));
  }

  private take(message: ToBrowser): void {
    switch (message.type) {
      case "log":
        if (message.updates.length > 0) this.client.receive(message.updates);
        this.point = message.point;
        this.settle(message.received);
        break;
      case "document":
        this.isRestored =
          message.history === "restored" ||
          (message.history === "cleaned" && this.holdsMoreThan(message.stateVector));
        if (this.isRestored) break;
        this.client.receive([message.update]);
        this.point = message.point;
        if (this.holdsMoreThan(message.stateVector)) {
          throw new Error("A browser holds text that the server lacks");
        }
        break;
      case "ready":
        this.isReady = !this.isRestored;
        this.sendUnsettled();
        break;
    }
  }

  private settle(received: number): void {
    this.unsettled = this.unsettled.filter(({ number }) => number === null || number > received);
    const waiting = this.unsettled.reduce((sum, { edits }) => sum + edits, this.recent.length);
    this.client.guard.stored({ except: waiting });
  }

  /** Whether there is anything here that is neither on the server nor still to be sent. */
  private holdsMoreThan(stateVector: Uint8Array): boolean {
    const { doc } = this.client;
    const stored = Y.decodeStateVector(stateVector);
    const here = Y.decodeStateVector(Y.encodeStateVector(doc));
    this.flush();
    const [firstUnsent] = this.unsettled.flatMap(
      ({ update }) => Y.parseUpdateMeta(update).from.get(doc.clientID) ?? [],
    );
    if (firstUnsent !== undefined) here.set(doc.clientID, firstUnsent);
    return Array.from(here).some(([client, clock]) => clock > (stored.get(client) ?? 0));
  }
}
