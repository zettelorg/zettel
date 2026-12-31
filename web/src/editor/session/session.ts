import type * as Y from "yjs";

import type {
  AccessLevel,
  PageId,
  PageServerMessage,
  StorageState,
  WorkspaceId,
} from "@/api/types";
import { backoff } from "@/lib/backoff";
import { elapsed } from "@/lib/elapsed";
import { sessionOver, signInCount } from "@/lib/session-end";

import { type CatchUp, encodeAwareness, hear, type Point, updatesIn } from "./codec";
import type { UnsentText } from "./copy-offer";
import { Bodies } from "./bodies";
import { applyStored, type Body, isRestored, joinOf, makeBody, mayWrite } from "./document";
import { type Effect, type Event, initial, step } from "./machine";
import { Late } from "./late";
import { Link } from "./link";
import { Offering } from "./offering";
import { Outbox } from "./outbox";
import { type SaveState, saveStateOf } from "./save-state";
import type { SessionHooks, Typing, View } from "./view";

export type { Body } from "./document";
export type { Connect, SessionHooks, View } from "./view";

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
  /** What of it is on screen for copying, and its unsent words line by line. */
  readonly offering: Offering;
  /** What is typed into a document that was given up a moment ago. */
  readonly late: Late;
  private readonly stopWatching: () => void;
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
      frame: (bytes) => {
        hear(bytes, {
          catchUp: (frame) => this.catchUp(frame),
          told: (message) => this.told(message),
          presence: (update) => this.body.presence.receive(update),
          // The socket is given up, and the same is asked for again.
          broken: () => this.handle({ type: "lost" }),
        });
      },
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
    this.offering = new Offering({
      page,
      doc: () => this.body.doc,
      updates: () => this.outbox.list.updates(),
      revision: () => this.outbox.revision,
      seen: () => this.bodies.wasSeen,
      maker: hooks.maker,
      offer: hooks.offer,
    });
    this.late = new Late({ page, offer: hooks.offer, changed: () => this.changed() });
    this.stopWatching = sessionOver.subscribe(() => this.sessionChanged());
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
      typing: this.typing,
      level: this.level,
      save: this.saveState(),
      phase: this.state.phase,
      present: this.body.presence.present,
    };
    return this.snapshot;
  }

  /** Whether the session has ended, as the app or this page's own socket was told. */
  private get isSignedOut(): boolean {
    const { phase } = this.state;
    return sessionOver.is() || (phase.is === "offline" && phase.waiting === "sign_in");
  }

  /** After the session has ended the page is to read and copy: what is typed could never be saved. */
  private get typing(): Typing {
    const may = mayWrite(this.level) && !this.isSignedOut && this.state.phase.is !== "stopped";
    if (may && this.bodies.hasText) return "open";
    // A document that was given up and is still on screen takes typing for a moment more.
    return may && this.late.isOpen && this.bodies.isRenewing ? "held" : "closed";
  }

  /** Whether it has changes that the server has not stored. */
  get hasUnsent(): boolean {
    return this.outbox.hasUnsent;
  }

  /** What of it is not stored, in words, or `null` when everything is. */
  get unsent(): UnsentText | null {
    return this.offering.unsent;
  }

  /** The document that the socket fills, for whatever else belongs to it. */
  get document(): Y.Doc {
    return this.body.doc;
  }

  /** Somebody looks at the page. Call the result when they do no more. */
  attach(): () => void {
    return this.bodies.attach();
  }

  /** The same person has signed in again. */
  resume(): void {
    this.handle({ type: "signed_in" });
  }

  /** The network is back, or somebody looks at the tab again. */
  wake(): void {
    this.handle({ type: "wake" });
    // A socket that is open may be dead without a word, after a sleep or on another network.
    this.link.doubt(this.hasUnsent);
  }

  /** The app has heard that the session ended, or that somebody signed in again. */
  private sessionChanged(): void {
    if (sessionOver.is() && this.hasUnsent && !this.offering.isFollowing)
      this.offering.make("signed_out");
    this.changed();
  }

  /** Ends it. Whoever calls this has made sure of what is unsent. */
  close(): void {
    if (this.isClosed) return;
    this.isClosed = true;
    this.link.end();
    this.dropped();
    clearTimeout(this.retryTimer);
    this.outbox.close();
    this.late.close();
    this.stopWatching();
    this.bodies.destroy();
    this.listeners.clear();
  }

  // The document.

  private newBody(former: Y.Doc | null): Body {
    const body: Body = makeBody(former, {
      edited: (update) => {
        if (body === this.body) this.edited(update);
        else this.late.edit(body.doc, update);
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
    if (this.hasUnsent && !this.offering.isKept) this.offering.make("started_over");
    const [took, { doc }, before] = [this.typing === "open", this.body, this.outbox.list.updates()];
    const why = this.offering.givenUp();
    this.outbox.list.clear();
    this.outbox.settled();
    this.bodies.renew();
    if (took && this.bodies.isRenewing) this.late.begin(doc, why, before);
    this.point = null;
    this.caught = [];
    this.stray = 0;
  }

  private edited(update: Uint8Array): void {
    if (!mayWrite(this.level)) {
      this.stray += 1;
      return;
    }
    this.outbox.edited(update);
    this.link.typed();
  }

  private saveState(): SaveState {
    return saveStateOf({
      phase: this.state.phase,
      // A document that was given up may still be on screen. Nothing is said about it: it can
      // hold words that were offered and are saved nowhere.
      shown: this.bodies.hasText,
      signedOut: this.isSignedOut,
      since: this.outbox.since,
      apart: this.outbox.apart,
      storage: this.storage,
      now: elapsed(),
      unsent: () => this.unsent,
    });
  }

  // The machine, and what it asks for.

  private handle(event: Event): void {
    if (this.isClosed) return;
    const { state, effects } = step(this.state, event, { unsent: this.hasUnsent });
    this.state = state;
    for (const effect of effects) this.run(effect);
    this.outbox.linked();
    this.changed();
  }

  private run(effect: Effect): void {
    switch (effect.do) {
      case "connect":
        clearTimeout(this.retryTimer);
        this.link.open();
        break;
      case "disconnect":
        this.link.close();
        this.dropped();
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
        this.offering.make(effect.why);
        break;
      case "fresh":
        this.giveUp();
        break;
      case "hide":
        this.giveUp();
        this.bodies.hide();
        break;
      case "sign_in":
        // Told of a session that ended before somebody signed in again: only the socket is old.
        if (signInCount() !== this.link.signIns) this.handle({ type: "signed_in" });
        else this.hooks.signedOut();
        break;
      case "ask":
        void this.hooks.ask().then((answer) => this.handle({ type: "answered", answer }));
        break;
    }
  }

  private changed(): void {
    // What was typed late is on offer before anything else is said, such as that the session is over.
    if (this.late.isOpen && this.typing === "closed") this.late.end();
    this.offering.follow();
    this.snapshot = null;
    for (const listener of this.listeners) listener();
  }

  // The socket.

  /** The socket is gone, by whoever's doing. */
  private dropped(): void {
    this.caught = [];
    this.body.presence.forgetOthers();
  }

  private join(): void {
    const { doc } = this.body;
    this.outbox.list.rejoin();
    this.link.joined();
    this.link.send(joinOf(doc, this.point));
  }

  // What the server says.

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
    applyStored(this.body, updatesIn(frames), mayWrite(this.level));
    for (const frame of frames) {
      this.point = frame.point;
      this.outbox.settle(frame);
    }
    this.outbox.settled();
    this.body.guard.stored({ except: this.outbox.list.changes });
    this.changed();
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
    this.late.end();
    this.bodies.ready();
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
