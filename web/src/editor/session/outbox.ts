import type { Frame } from "@/api/page-socket";

import type { CompositionGate } from "../collab/composition";
import type { ClockRange } from "../collab/rescue";
import { encodeRescue, encodeUpdate } from "./codec";
import { UNSAVED_AFTER } from "./save-state";
import { Unsettled } from "./unsettled";

export interface OutboxHost {
  /** The gate of the document that is open: nothing goes out in the middle of a composed word. */
  gate: () => CompositionGate;
  /** The socket, if it takes changes at this moment: the server has said `ready` on it. */
  socket: () => { send(frame: Frame): void } | null;
  /** What the page says about its changes may be different now. */
  changed: () => void;
}

/**
 * This page view's own changes on their way out: collected for a moment, sent when the socket takes
 * them, and kept until the server has stored them. It sends the bytes the editor made and nothing
 * else, and names what the guard put back in front of the update that brings it.
 */
export class Outbox {
  readonly list = new Unsettled();
  private readonly host: OutboxHost;
  private sealTimer: ReturnType<typeof setTimeout> | undefined;
  private unsavedTimer: ReturnType<typeof setTimeout> | undefined;

  constructor(host: OutboxHost) {
    this.host = host;
  }

  get hasUnsent(): boolean {
    return !this.list.isEmpty;
  }

  putBack(clocks: readonly ClockRange[]): void {
    this.list.putBack(clocks);
  }

  edited(update: Uint8Array): void {
    this.list.edit(update, Date.now());
    this.sendSoon();
    this.watch();
    this.host.changed();
  }

  /** Sends what was collected when it is due, and not in the middle of a word that is composed. */
  private sendSoon(): void {
    const due = this.list.dueAt;
    if (due === null || this.sealTimer !== undefined) return;
    const send = () => {
      this.sealTimer = undefined;
      this.host.gate().whenIdle(() => this.send());
    };
    const wait = due - Date.now();
    if (wait <= 0) send();
    else this.sealTimer = setTimeout(send, wait);
  }

  /** Sends everything that has not gone out on the open socket, if that takes changes. */
  send(): void {
    const socket = this.host.socket();
    if (socket === null || this.list.isFrozen) return;
    this.list.seal(Date.now());
    for (const { rescue, update } of this.list.take()) {
      if (rescue.length > 0) socket.send(encodeRescue(rescue));
      socket.send(encodeUpdate(update));
    }
  }

  /** The server has confirmed something, or the list was emptied. */
  settled(): void {
    clearTimeout(this.unsavedTimer);
    this.unsavedTimer = undefined;
    this.watch();
  }

  /** Says again what the page shows about its changes when the oldest of them has waited too long. */
  private watch(): void {
    const { since } = this.list;
    if (since === null || this.unsavedTimer !== undefined) return;
    const wait = since + UNSAVED_AFTER - Date.now();
    if (wait <= 0) return;
    this.unsavedTimer = setTimeout(() => {
      this.unsavedTimer = undefined;
      this.host.changed();
      this.watch();
    }, wait);
  }

  close(): void {
    clearTimeout(this.sealTimer);
    clearTimeout(this.unsavedTimer);
  }
}
