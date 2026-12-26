import * as Y from "yjs";

import type { Client } from "../client";
import type { Join, Point, ToBrowser, ToServer } from "./messages";

/** The browser's side of the socket: what it still has to send, and when it may. */
export class Browser {
  private readonly client: Client;
  /** Edits of the last moments, not merged yet. */
  private recent: Uint8Array[] = [];
  /** Own updates that are not stored yet, in order, with their number on this socket. */
  private unsettled: { update: Uint8Array; number: number | null }[] = [];
  private point: Point | null = { seq: 0, epoch: 0 };
  private sent = 0;
  private send: ((message: ToServer) => void) | null = null;
  private isReady = false;
  /** The server was put back to an older state, so what is here must not be sent to it. */
  isRestored = false;

  constructor(client: Client) {
    this.client = client;
  }

  get isSaved(): boolean {
    return this.recent.length === 0 && this.unsettled.length === 0;
  }

  edit(update: Uint8Array): void {
    this.recent.push(update);
  }

  /** Merges the edits of a short while into one update, and sends it if it can. */
  flush(): void {
    if (this.recent.length === 0) return;
    this.unsettled.push({ update: Y.mergeUpdates(this.recent), number: null });
    this.recent = [];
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
    this.unsettled = this.unsettled.map(({ update }) => ({ update, number: null }));
  }

  /**
   * The page is loaded again: the same person, with another client id and nothing they typed before
   * counted as their own.
   */
  reload(clientId: number): void {
    if (!this.isSaved) throw new Error("Unsaved edits would be gone");
    this.client.doc.clientID = clientId;
    this.point = null;
  }

  private sendUnsettled(): void {
    if (!this.send || !this.isReady) return;
    for (const own of this.unsettled) {
      if (own.number !== null) continue;
      this.sent += 1;
      own.number = this.sent;
      this.send({ type: "update", update: own.update });
    }
  }

  receive(message: ToBrowser): void {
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
    if (this.isSaved) this.client.guard.allStored();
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
