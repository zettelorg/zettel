import * as Y from "yjs";

import type { Frame } from "@/api/page-socket";
import { elapsed } from "@/lib/elapsed";

import type { CompositionGate } from "../collab/composition";
import type { ClockRange } from "../collab/rescue";
import { type CatchUp, encodeRescue, encodeUpdate } from "./codec";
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
  /**
   * Whether what was collected waits for the end of a composed word, or when something last got
   * through after such a wait.
   */
  private gate: { is: "holding" } | { is: "passed"; at: number } = { is: "passed", at: 0 };
  private apartSince: number | null = null;
  /** Counts up whenever the list, or the text it is about, may be another. */
  revision = 0;

  constructor(host: OutboxHost) {
    this.host = host;
  }

  /**
   * Since when the oldest change that is not stored could have been on its way, or `null` when all
   * are stored. A change that waits for the end of a composed word is not late: nothing is wrong
   * with the connection, and somebody who writes Japanese composes for seconds at every phrase.
   */
  get since(): number | null {
    const { since } = this.list;
    if (since === null) return null;
    return this.gate.is === "holding" ? elapsed() : Math.max(since, this.gate.at);
  }

  /**
   * Since when no socket takes changes, or `null` while one does. For as long, nothing that others
   * write arrives either.
   */
  get apart(): number | null {
    return this.apartSince;
  }

  /** The connection may have come or gone. */
  linked(): void {
    if (this.host.socket() !== null) this.apartSince = null;
    else this.apartSince ??= elapsed();
    this.watch();
  }

  get hasUnsent(): boolean {
    return !this.list.isEmpty;
  }

  putBack(clocks: readonly ClockRange[]): void {
    this.list.putBack(clocks);
  }

  edited(update: Uint8Array): void {
    this.revision += 1;
    this.list.edit(update, elapsed());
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
      const went = { through: false };
      this.host.gate().whenIdle(() => {
        went.through = true;
        this.send();
        if (this.gate.is !== "holding") return;
        // The two seconds begin now: until here the text only waited for the end of a word.
        this.gate = { is: "passed", at: elapsed() };
        this.settled();
      });
      // Without a word that is being composed it went out at once, and nothing begins anew.
      if (!went.through) this.gate = { is: "holding" };
    };
    const wait = due - elapsed();
    if (wait <= 0) send();
    else this.sealTimer = setTimeout(send, wait);
  }

  /** Sends everything that has not gone out on the open socket, if that takes changes. */
  send(): void {
    const socket = this.host.socket();
    if (socket === null || this.list.isFrozen) return;
    this.list.seal(elapsed());
    for (const { rescue, update } of this.list.take()) {
      if (rescue.length > 0) socket.send(encodeRescue(rescue));
      socket.send(encodeUpdate(update));
    }
  }

  /** Takes off the list what a frame of the server shows to be stored. */
  settle(frame: CatchUp): void {
    this.revision += 1;
    if (frame.type === "document") {
      this.list.dropCovered(Y.decodeStateVector(frame.stateVector));
      return;
    }
    this.list.received(frame.received);
    this.list.dropStored(frame.updates);
  }

  /** The server has confirmed something, or the list was emptied. */
  settled(): void {
    clearTimeout(this.unsavedTimer);
    this.unsavedTimer = undefined;
    this.watch();
  }

  /**
   * Says again what the page shows when the oldest of its changes has waited too long, or, with
   * none, the connection.
   */
  private watch(): void {
    const since = this.since ?? this.apartSince;
    if (since === null || this.unsavedTimer !== undefined) return;
    const due = since + UNSAVED_AFTER;
    if (due > elapsed()) this.wake(due);
  }

  /**
   * Asks the page to look again once `due` has passed by the clock that it reads itself. A timer
   * may come a moment early by that clock: the page would then say once more that all is well, and
   * nobody would ask it again.
   */
  private wake(due: number): void {
    this.unsavedTimer = setTimeout(
      () => {
        this.unsavedTimer = undefined;
        if (due > elapsed()) {
          this.wake(due);
          return;
        }
        this.host.changed();
        this.watch();
      },
      Math.ceil(due - elapsed()),
    );
  }

  close(): void {
    clearTimeout(this.sealTimer);
    clearTimeout(this.unsavedTimer);
  }
}
