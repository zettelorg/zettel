import * as Y from "yjs";

import type { PageSocket, PageSocketHandlers } from "@/api/page-socket";
import type {
  AccessLevel,
  PageId,
  PageServerMessage,
  PresentPerson,
  StorageState,
  WorkspaceId,
} from "@/api/types";
import { backoff, wasGood } from "@/lib/backoff";

import { bodyOf, createBody, openBody, type PageBody as BodyParts } from "../collab/body";
import { DOC_SCHEMA_VERSION } from "../schema/nodes";
import {
  decodeServerFrame,
  encodeAwareness,
  encodeJoin,
  encodeRescue,
  encodeUpdate,
  type Point,
  type ServerFrame,
} from "./codec";
import { type CopyOffer, unsentIn, type UnsentText, wholeText } from "./copy-offer";
import {
  type Effect,
  type Event,
  initial,
  type OfferReason,
  type PageAnswer,
  type Phase,
  step,
} from "./machine";
import { Presence } from "./presence";
import { type SaveState, saveStateOf, UNSAVED_AFTER } from "./save-state";
import { Unsettled } from "./unsettled";

/** Marks what came from the network: it is not this page view's change, and is never sent. */
export const FROM_SERVER = { name: "server" };

/** The server says something at least every 20 s. After this long without a word, it is gone. */
export const SILENCE_MS = 45_000;

const WRITES = { view: false, comment: false, edit: true, full: true } as const satisfies Record<
  AccessLevel,
  boolean
>;

/** Whether the server lets this person change the page. Nobody may before it has said so. */
const mayWrite = (level: AccessLevel | null): boolean => level !== null && WRITES[level];

/** The document of a page view, and everything that is bound to it. */
export interface Body extends BodyParts {
  doc: Y.Doc;
  presence: Presence;
}

export type Connect = (workspace: WorkspaceId, page: PageId, on: PageSocketHandlers) => PageSocket;

/** What a session needs from outside, and tells it. */
export interface SessionHooks {
  connect: Connect;
  /** Asks the server for the page, when its socket keeps closing without a reason. */
  ask: () => Promise<PageAnswer>;
  /** Shows text for copying until the person closes it. */
  offer: (offer: Omit<CopyOffer, "id">) => void;
  /** The server has said that the session is over. */
  signedOut: () => void;
}

/** A page view as whoever draws it sees it. A new object whenever something in it has changed. */
export interface View {
  /** The document to show, or `null` while there is no text to show. */
  body: Body | null;
  /** Whether typing is taken. */
  editable: boolean;
  level: AccessLevel | null;
  save: SaveState;
  phase: Phase;
  present: readonly PresentPerson[];
}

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
  private body: Body;
  /** The document that was given up, on screen until the new one has its text. */
  private former: Body | null = null;
  /** The last stored state that this document has all of. */
  private point: Point | null = null;
  private level: AccessLevel | null = null;
  private readonly unsettled = new Unsettled();
  private socket: PageSocket | null = null;
  /** Counts the sockets, so that nothing a former one said is taken for the open one's. */
  private connection = 0;
  private openedAt: number | null = null;
  /** The catch-up, kept until the server says who this person is on the page. */
  private caught: CatchUp[] = [];
  private shown = false;
  private isHidden = false;
  private storage: StorageState = "ok";
  /** Changes that a reader's editor made by itself. The server never got them. */
  private stray = 0;
  private views = 0;
  private offeredAt: Body | null = null;
  private hasOfferedSignOut = false;
  private isClosed = false;
  private retryTimer: ReturnType<typeof setTimeout> | undefined;
  private silenceTimer: ReturnType<typeof setTimeout> | undefined;
  private sealTimer: ReturnType<typeof setTimeout> | undefined;
  private unsavedTimer: ReturnType<typeof setTimeout> | undefined;
  private readonly listeners = new Set<() => void>();
  private snapshot: View | null = null;

  constructor(workspace: WorkspaceId, page: PageId, hooks: SessionHooks) {
    this.workspace = workspace;
    this.page = page;
    this.hooks = hooks;
    this.body = this.makeBody(null);
    this.run({ do: "connect" });
  }

  // What others see of it.

  subscribe(listener: () => void): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  get view(): View {
    this.snapshot ??= {
      body: this.shownBody(),
      editable: this.shown && mayWrite(this.level) && this.state.phase.is !== "stopped",
      level: this.level,
      save: this.saveState(),
      phase: this.state.phase,
      present: this.body.presence.present,
    };
    return this.snapshot;
  }

  /** Whether it has changes that the server has not stored. */
  get hasUnsent(): boolean {
    return !this.unsettled.isEmpty;
  }

  /** Somebody looks at the page. Call the result when they do no more. */
  attach(): () => void {
    this.views += 1;
    this.body.presence.show();
    return () => {
      this.views -= 1;
      if (this.views === 0) this.body.presence.leave();
    };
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
    this.disconnect();
    for (const timer of [this.retryTimer, this.sealTimer, this.unsavedTimer]) clearTimeout(timer);
    this.destroy(this.body);
    if (this.former) this.destroy(this.former);
    this.listeners.clear();
  }

  // The document.

  private makeBody(former: Y.Doc | null): Body {
    const doc = createBody(former);
    const parts = openBody(doc);
    const presence = new Presence(
      doc,
      (update) => this.tellPresence(update),
      () => this.changed(),
    );
    doc.on("update", (update: Uint8Array, _origin: unknown, _doc: Y.Doc, tr: Y.Transaction) => {
      if (tr.local && doc === this.body.doc) this.edited(update);
    });
    parts.guard.onPutBack((putBack) => {
      this.unsettled.putBack(putBack.flatMap(({ clocks }) => clocks));
    });
    return { ...parts, doc, presence };
  }

  private destroy({ doc, presence, gate }: Body): void {
    // What waits for the end of a word runs now, and finds its socket gone.
    gate.close();
    presence.destroy();
    doc.destroy();
  }

  private shownBody(): Body | null {
    if (this.isHidden) return null;
    return this.shown ? this.body : this.former;
  }

  /**
   * Gives the document up. What it holds and the server lacks is offered first, here, whoever asked
   * and for whatever reason, so that no way to this place can leave it out.
   */
  private giveUp(): void {
    if (this.hasUnsent && this.offeredAt !== this.body) this.offer("started_over");
    this.unsettled.clear();
    const old = this.body;
    const held = old.guard.held();
    if (this.former) this.destroy(this.former);
    this.former = this.shown ? old : null;
    this.body = this.makeBody(old.doc);
    if (this.former === null) this.destroy(old);
    else old.presence.leave();
    if (held.length > 0) this.body.guard.restore(held);
    if (this.views > 0) this.body.presence.show();
    this.point = null;
    this.caught = [];
    this.shown = false;
    this.stray = 0;
  }

  private offer(why: OfferReason): void {
    if (why === "signed_out" && this.hasOfferedSignOut) return;
    const body = bodyOf(this.body.doc);
    const unsent: UnsentText =
      why === "restored" ? { text: wholeText(body), others: 0 } : this.unsentText();
    this.offeredAt = this.body;
    if (why === "signed_out") this.hasOfferedSignOut = true;
    this.hooks.offer({ page: this.page, why, ...unsent });
  }

  private unsentText(): UnsentText {
    return unsentIn(bodyOf(this.body.doc), this.unsettled.updates());
  }

  // This page view's own changes.

  private edited(update: Uint8Array): void {
    if (!mayWrite(this.level)) {
      this.stray += 1;
      return;
    }
    this.unsettled.edit(update, Date.now());
    this.sendSoon();
    this.watchUnsaved();
    this.changed();
  }

  /** Says again what the page shows about its changes when the oldest of them has waited too long. */
  private watchUnsaved(): void {
    const since = this.unsettled.since;
    if (since === null || this.unsavedTimer !== undefined) return;
    const wait = since + UNSAVED_AFTER - Date.now();
    if (wait <= 0) return;
    this.unsavedTimer = setTimeout(() => {
      this.unsavedTimer = undefined;
      this.changed();
      this.watchUnsaved();
    }, wait);
  }

  /** Sends what was collected when it is due, and not in the middle of a word that is composed. */
  private sendSoon(): void {
    const due = this.unsettled.dueAt;
    if (due === null || this.sealTimer !== undefined) return;
    const send = () => {
      this.sealTimer = undefined;
      this.body.gate.whenIdle(() => this.send());
    };
    const wait = due - Date.now();
    if (wait <= 0) send();
    else this.sealTimer = setTimeout(send, wait);
  }

  private send(): void {
    const { phase } = this.state;
    if (this.socket === null || phase.is !== "live" || this.unsettled.isFrozen) return;
    this.unsettled.seal(Date.now());
    for (const { rescue, update } of this.unsettled.take()) {
      if (rescue.length > 0) this.socket.send(encodeRescue(rescue));
      this.socket.send(encodeUpdate(update));
    }
  }

  private settled(): void {
    clearTimeout(this.unsavedTimer);
    this.unsavedTimer = undefined;
    if (this.unsettled.isEmpty) this.body.guard.allStored();
    else this.watchUnsaved();
    this.changed();
  }

  private saveState(): SaveState {
    return saveStateOf({
      phase: this.state.phase,
      shown: this.shown || this.former !== null,
      since: this.unsettled.since,
      storage: this.storage,
      now: Date.now(),
      unsent: () => (this.hasUnsent ? this.unsentText() : null),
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
        return this.connect();
      case "disconnect":
        return this.disconnect();
      case "join":
        return this.join();
      case "send":
        return this.send();
      case "wait":
        this.retryTimer = setTimeout(
          () => this.handle({ type: "retry" }),
          Math.max(effect.atLeast, backoff(effect.failures)),
        );
        return;
      case "offer":
        return this.offer(effect.why);
      case "fresh":
        return this.giveUp();
      case "hide":
        this.giveUp();
        this.isHidden = true;
        return;
      case "sign_in":
        return this.hooks.signedOut();
      case "ask":
        void this.hooks.ask().then((answer) => this.handle({ type: "answered", answer }));
        return;
    }
  }

  private changed(): void {
    this.snapshot = null;
    for (const listener of this.listeners) listener();
  }

  // The socket.

  private connect(): void {
    clearTimeout(this.retryTimer);
    this.connection += 1;
    const mine = this.connection;
    /** At the gate, in the order it came, and only while this socket is the open one. */
    const heard = (act: () => void) => {
      this.body.gate.whenIdle(() => {
        if (mine === this.connection && !this.isClosed) act();
      });
    };
    this.openedAt = null;
    this.socket = this.hooks.connect(this.workspace, this.page, {
      opened: () => heard(() => this.handle({ type: "opened" })),
      frame: (bytes) => heard(() => this.heard(bytes)),
      closed: (code) => heard(() => this.closedWith(code)),
    });
  }

  private disconnect(): void {
    this.socket?.close();
    this.forget();
  }

  /** The socket is gone, by whoever's doing. */
  private forget(): void {
    this.socket = null;
    this.connection += 1;
    this.caught = [];
    clearTimeout(this.silenceTimer);
    this.body.presence.forgetOthers();
  }

  private closedWith(code: number): void {
    const held = wasGood(this.openedAt);
    this.forget();
    this.handle({ type: "closed", code, held });
  }

  private join(): void {
    const { doc } = this.body;
    this.openedAt = Date.now();
    this.unsettled.rejoin();
    this.listen();
    this.socket?.send(
      encodeJoin({
        schemaVersion: DOC_SCHEMA_VERSION,
        clientId: doc.clientID,
        point: this.point,
        stateVector: Y.encodeStateVector(doc),
      }),
    );
  }

  /** Starts the wait for the server's next word anew. */
  private listen(): void {
    clearTimeout(this.silenceTimer);
    this.silenceTimer = setTimeout(() => this.handle({ type: "lost" }), SILENCE_MS);
  }

  private tellPresence(update: Uint8Array): void {
    if (this.state.phase.is === "live") this.socket?.send(encodeAwareness(update));
  }

  // What the server says.

  private heard(bytes: Uint8Array): void {
    this.listen();
    const frame = decodeServerFrame(bytes);
    switch (frame.type) {
      case "log":
      case "document":
        return this.catchUp(frame);
      case "message":
        return this.told(frame.message);
      case "awareness":
        return this.body.presence.receive(frame.update);
      case "unreadable":
        // A message of a kind this build does not know says nothing it needs. A broken frame may
        // have held anything, so the socket is given up and the same is asked for again.
        if (frame.of === "frame") this.handle({ type: "lost" });
        return;
    }
  }

  private catchUp(frame: CatchUp): void {
    if (frame.type === "document" && this.isRestored(frame)) {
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
    if (updates.length > 0) this.apply(updates);
    for (const frame of frames) {
      this.point = frame.point;
      if (frame.type === "log") this.unsettled.received(frame.received);
    }
    this.settled();
  }

  private apply(updates: readonly Uint8Array[]): void {
    const { doc, guard } = this.body;
    // A repair is an edit, and a reader may make none.
    if (mayWrite(this.level)) guard.applyBatch(updates, FROM_SERVER);
    else {
      const all = () => updates.forEach((update) => Y.applyUpdate(doc, update, FROM_SERVER));
      Y.transact(doc, all, FROM_SERVER, false);
    }
  }

  /**
   * Whether the server was put back to an older state under this document. It says so when it knows.
   * When it cannot tell, the clocks do: this document then holds more of somebody than the server,
   * or more of its own than what it still has to send.
   */
  private isRestored({ history, stateVector }: Extract<CatchUp, { type: "document" }>): boolean {
    if (history !== "unknown") return history === "restored";
    const { doc } = this.body;
    const stored = Y.decodeStateVector(stateVector);
    const here = Y.decodeStateVector(Y.encodeStateVector(doc));
    const firstUnsent = this.unsettled.firstClock(doc.clientID);
    if (firstUnsent !== null) here.set(doc.clientID, firstUnsent);
    // What a reader's editor wrote by itself was never the server's to lose.
    if (this.stray > 0) here.delete(doc.clientID);
    return [...here].some(([client, clock]) => clock > (stored.get(client) ?? 0));
  }

  private told(message: PageServerMessage): void {
    switch (message.type) {
      case "ready":
        return this.ready(message.level);
      case "level":
        return this.setLevel(message.level);
      case "refused":
        this.unsettled.refused(message.first);
        return this.handle({ type: "refused", reason: message.reason });
      case "storage":
        this.storage = message.state;
        return this.changed();
    }
  }

  private ready(level: AccessLevel): void {
    this.level = level;
    const caught = this.caught;
    this.caught = [];
    this.take(caught);
    this.shown = true;
    this.isHidden = false;
    if (this.former) this.destroy(this.former);
    this.former = null;
    this.hasOfferedSignOut = false;
    this.handle({ type: "ready" });
    if (this.views > 0) this.body.presence.tell();
    this.setLevel(level);
  }

  private setLevel(level: AccessLevel): void {
    this.level = level;
    // The document has changes of its own that the server never got: nothing it sends would fit.
    if (mayWrite(level) && this.stray > 0) this.handle({ type: "unusable" });
    this.changed();
  }
}
