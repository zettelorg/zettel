import * as Y from "yjs";

import type {
  AccessLevel,
  PageId,
  PageServerMessage,
  StorageState,
  WorkspaceId,
} from "@/api/types";
import { backoff } from "@/lib/backoff";

import { bodyOf } from "../collab/body";
import { DOC_SCHEMA_VERSION } from "../schema/nodes";
import {
  decodeServerFrame,
  encodeAwareness,
  encodeJoin,
  type Point,
  type ServerFrame,
} from "./codec";
import { unsentIn, type UnsentText, wholeText } from "./copy-offer";
import { Bodies } from "./bodies";
import { applyStored, type Body, isRestored, makeBody, mayWrite } from "./document";
import { type Effect, type Event, initial, type OfferReason, step } from "./machine";
import { Link } from "./link";
import { Outbox } from "./outbox";
import { type SaveState, saveStateOf } from "./save-state";
import type { SessionHooks, View } from "./view";

export type { Body } from "./document";
export type { Connect, SessionHooks, View } from "./view";

type CatchUp = Extract<ServerFrame, { type: "log" | "document" }>;

/**
 * One page, open in this tab: its document, its socket, and its own changes until they are stored.
 *
 * - Everything from the network waits at the gate (not while a word is being composed) and goes
 *   through the guard, which puts back what others deleted without having seen it.
 * - Only this page view's own changes are sent, as the bytes the editor made, and what the guard put
 *   back is named in front of the update that brings it.
 * - The document is given up in one place, `giveUp`, which offers what is unsent first.
 */
export class Session {
  readonly workspace: WorkspaceId;
  readonly page: PageId;
  private readonly hooks: SessionHooks;
  private state = initial;
  private readonly bodies: Bodies;
  /** The last stored state that this document has all of. */
  private point: Point | null = null;
  private level: AccessLevel | null = null;
  private readonly outbox: Outbox;
  private readonly link: Link;
  /** The catch-up, kept until the server says who this person is on the page. */
  private caught: CatchUp[] = [];
  private storage: StorageState = "ok";
  /** Changes that a reader's editor made by itself. The server never got them. */
  private stray = 0;
  /** The document whose unsent changes were offered last. */
  private offeredAt: Body | null = null;
  private hasOfferedSignOut = false;
  private isClosed = false;
  private retryTimer: ReturnType<typeof setTimeout> | undefined;
  private readonly listeners = new Set<() => void>();
  private snapshot: View | null = null;

  constructor(workspace: WorkspaceId, page: PageId, hooks: SessionHooks) {
    this.workspace = workspace;
    this.page = page;
    this.hooks = hooks;
    this.link = new Link({
      connect: (on) => hooks.connect(workspace, page, on),
      gate: () => this.body.gate,
      opened: () => this.handle({ type: "opened" }),
      frame: (bytes) => this.heard(bytes),
      closed: (code, held) => {
        this.dropped();
        this.handle({ type: "closed", code, held });
      },
      silent: () => this.handle({ type: "lost" }),
    });
    this.outbox = new Outbox({
      gate: () => this.body.gate,
      socket: () => (this.state.phase.is === "live" ? this.link : null),
      changed: () => this.changed(),
    });
    this.bodies = new Bodies((former) => this.newBody(former));
    this.run({ do: "connect" });
  }

  /** The document that the socket fills. */
  private get body(): Body {
    return this.bodies.current;
  }

  // What others see of it.

  subscribe(listener: () => void): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  get view(): View {
    this.snapshot ??= {
      body: this.bodies.onScreen,
      editable: this.bodies.hasText && mayWrite(this.level) && this.state.phase.is !== "stopped",
      level: this.level,
      save: this.saveState(),
      phase: this.state.phase,
      present: this.body.presence.present,
    };
    return this.snapshot;
  }

  /** Whether it has changes that the server has not stored. */
  get hasUnsent(): boolean {
    return this.outbox.hasUnsent;
  }

  /** What of it is not stored, in words, or `null` when everything is. */
  get unsent(): UnsentText | null {
    if (!this.hasUnsent) return null;
    return unsentIn(bodyOf(this.body.doc), this.outbox.list.updates());
  }

  /** Somebody looks at the page. Call the result when they do no more. */
  attach(): () => void {
    return this.bodies.attach();
  }

  /** The same person has signed in again. */
  resume(): void {
    this.hasOfferedSignOut = false;
    this.handle({ type: "signed_in" });
  }

  /** The network is back, or somebody looks at the tab again. */
  wake(): void {
    this.handle({ type: "wake" });
  }

  /**
   * Somebody is about to be asked to sign in. What is unsent is shown first, and only once: after
   * that question nothing of this person may appear that was not there before.
   */
  offerBeforeSignIn(): void {
    if (this.hasUnsent) this.offer("signed_out");
    this.hasOfferedSignOut = true;
  }

  /** Ends it. Whoever calls this has made sure of what is unsent. */
  close(): void {
    if (this.isClosed) return;
    this.isClosed = true;
    this.link.end();
    this.dropped();
    clearTimeout(this.retryTimer);
    this.outbox.close();
    this.bodies.destroy();
    this.listeners.clear();
  }

  // The document.

  private newBody(former: Y.Doc | null): Body {
    const body: Body = makeBody(former, {
      edited: (update) => {
        if (body === this.body) this.edited(update);
      },
      putBack: (clocks) => this.outbox.putBack(clocks),
      presence: (update) => {
        if (this.state.phase.is === "live") this.link.send(encodeAwareness(update));
      },
      changed: () => this.changed(),
    });
    return body;
  }

  /**
   * Gives the document up. What it holds and the server lacks is offered first, here, whoever asked
   * and for whatever reason, so that no way to this place can leave it out.
   */
  private giveUp(): void {
    if (this.hasUnsent && this.offeredAt !== this.body) this.offer("started_over");
    this.outbox.list.clear();
    this.outbox.settled();
    this.bodies.renew();
    this.point = null;
    this.caught = [];
    this.stray = 0;
  }

  private offer(why: OfferReason): void {
    if (why === "signed_out" && this.hasOfferedSignOut) return;
    const all = { text: wholeText(bodyOf(this.body.doc)), others: 0 };
    const unsent = why === "restored" ? all : (this.unsent ?? { text: "", others: 0 });
    this.offeredAt = this.body;
    if (why === "signed_out") this.hasOfferedSignOut = true;
    this.hooks.offer({ page: this.page, document: this.body.doc.clientID, why, ...unsent });
  }

  private edited(update: Uint8Array): void {
    if (mayWrite(this.level)) this.outbox.edited(update);
    else this.stray += 1;
  }

  private settled(): void {
    this.outbox.settled();
    if (!this.hasUnsent) this.body.guard.allStored();
    this.changed();
  }

  private saveState(): SaveState {
    return saveStateOf({
      phase: this.state.phase,
      // A document that was given up may still be on screen. Nothing is said about it: it can
      // hold words that were offered and are saved nowhere.
      shown: this.bodies.hasText,
      since: this.outbox.list.since,
      storage: this.storage,
      now: Date.now(),
      unsent: () => this.unsent,
    });
  }

  // The machine, and what it asks for.

  private handle(event: Event): void {
    if (this.isClosed) return;
    const { state, effects } = step(this.state, event, { unsent: this.hasUnsent });
    this.state = state;
    for (const effect of effects) this.run(effect);
    this.changed();
  }

  private run(effect: Effect): void {
    switch (effect.do) {
      case "connect":
        this.connect();
        break;
      case "disconnect":
        this.disconnect();
        break;
      case "join":
        this.join();
        break;
      case "send":
        this.outbox.send();
        break;
      case "wait":
        this.retryTimer = setTimeout(
          () => this.handle({ type: "retry" }),
          Math.max(effect.atLeast, backoff(effect.failures)),
        );
        break;
      case "offer":
        this.offer(effect.why);
        break;
      case "fresh":
        this.giveUp();
        break;
      case "hide":
        this.giveUp();
        this.bodies.hide();
        break;
      case "sign_in":
        this.hooks.signedOut();
        break;
      case "ask":
        void this.hooks.ask().then((answer) => this.handle({ type: "answered", answer }));
        break;
    }
  }

  private changed(): void {
    this.snapshot = null;
    for (const listener of this.listeners) listener();
  }

  // The socket.

  private connect(): void {
    clearTimeout(this.retryTimer);
    this.link.open();
  }

  private disconnect(): void {
    this.link.close();
    this.dropped();
  }

  /** The socket is gone, by whoever's doing. */
  private dropped(): void {
    this.caught = [];
    this.body.presence.forgetOthers();
  }

  private join(): void {
    const { doc } = this.body;
    this.outbox.list.rejoin();
    this.link.joined();
    this.link.send(
      encodeJoin({
        schemaVersion: DOC_SCHEMA_VERSION,
        clientId: doc.clientID,
        point: this.point,
        stateVector: Y.encodeStateVector(doc),
      }),
    );
  }

  // What the server says.

  private heard(bytes: Uint8Array): void {
    const frame = decodeServerFrame(bytes);
    switch (frame.type) {
      case "log":
      case "document":
        this.catchUp(frame);
        break;
      case "message":
        this.told(frame.message);
        break;
      case "awareness":
        this.body.presence.receive(frame.update);
        break;
      case "unreadable":
        // A message of a kind this build does not know says nothing it needs. A broken frame may
        // have held anything, so the socket is given up and the same is asked for again.
        if (frame.of === "frame") this.handle({ type: "lost" });
        break;
    }
  }

  private catchUp(frame: CatchUp): void {
    const { doc } = this.body;
    const unsentFrom = this.outbox.list.firstClock(doc.clientID);
    if (frame.type === "document" && isRestored(doc, frame, unsentFrom, this.stray === 0)) {
      this.handle({ type: "restored" });
    } else if (this.state.phase.is === "joining") {
      this.caught.push(frame);
    } else {
      this.take([frame]);
    }
  }

  /**
   * Applies what the server has stored, moves the point, and only then counts what is confirmed: a
   * point that moved before its update was applied would make the next Join skip that update.
   */
  private take(frames: readonly CatchUp[]): void {
    const updates = frames.flatMap((frame) =>
      frame.type === "log" ? frame.updates : [frame.update],
    );
    if (updates.length > 0) applyStored(this.body, updates, mayWrite(this.level));
    for (const frame of frames) {
      this.point = frame.point;
      if (frame.type === "log") this.outbox.list.received(frame.received);
    }
    this.settled();
  }

  private told(message: PageServerMessage): void {
    switch (message.type) {
      case "ready":
        this.ready(message.level);
        break;
      case "level":
        this.setLevel(message.level);
        break;
      case "refused":
        this.outbox.list.refused(message.first);
        this.handle({ type: "refused", reason: message.reason });
        break;
      case "storage":
        this.storage = message.state;
        this.changed();
        break;
    }
  }

  private ready(level: AccessLevel): void {
    this.level = level;
    const caught = this.caught;
    this.caught = [];
    this.take(caught);
    this.bodies.ready();
    this.hasOfferedSignOut = false;
    this.handle({ type: "ready" });
    this.bodies.announce();
    this.setLevel(level);
  }

  private setLevel(level: AccessLevel): void {
    this.level = level;
    // The document has changes of its own that the server never got: nothing it sends would fit.
    if (mayWrite(level) && this.stray > 0) this.handle({ type: "unusable" });
    this.changed();
  }
}
