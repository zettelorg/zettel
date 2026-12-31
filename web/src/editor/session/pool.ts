import { openPageSocket } from "@/api/page-socket";
import type { PageId, WorkspaceId } from "@/api/types";
import { onWake } from "@/lib/backoff";
import { sessionHasEnded } from "@/lib/session-end";

import { uploadsOf } from "../ui/files/lazy";
import { askPage } from "./ask";
import { board, type Elsewhere, isNoWork, type UnsavedWork, type WayOut } from "./board";
import { leaveWhenSaved } from "./leaving";
import type { PageAnswer } from "./machine";
import { type Connect, Session } from "./session";
import type { Maker } from "./view";
import { hasWork, wordsToKeep, workOf } from "./work";

/** How many pages are kept open at most, the ones on screen among them. */
export const WARM_PAGES = 5;
/** How long a page stays open that was opened because somebody pointed at a link to it. */
export const PREFETCH_MS = 15_000;
/**
 * Whether a page that nobody looks at has come to its end: it has stopped, and holds nothing of the
 * person. Whoever opens that page again gets a new start, and not the old end.
 */
function isOver({ session, holders }: Entry): boolean {
  return holders === 0 && session.view.phase.is === "stopped" && !hasWork(session);
}

/** Whether the server takes no more of this account until something of it is closed. */
function waitsForRoom(session: Session): boolean {
  const { phase } = session.view;
  return phase.is === "offline" && phase.waiting === "room";
}

export interface PoolHooks {
  connect: Connect;
  ask: (workspace: WorkspaceId, page: PageId) => Promise<PageAnswer>;
}

interface Entry {
  session: Session;
  /** How many page views show it. */
  holders: number;
  /** Ends what others see of this tab on the page. */
  seen: () => void;
  /** Counts up with every use: the lowest was used longest ago. */
  usedAt: number;
  stop: () => void;
}

/**
 * The pages that are open in this tab. A page that was looked at stays open for a while, so that
 * coming back to it shows its text at once, and one that somebody points at is opened ahead of the
 * click. A page with changes that are not stored is never closed to make room.
 */
export class Pool {
  private readonly hooks: PoolHooks;
  private readonly entries = new Map<PageId, Entry>();
  private uses = 0;
  /** The one page that is open only because somebody pointed at it. */
  private ahead: { page: PageId; timer: ReturnType<typeof setTimeout> } | null = null;
  private readonly stop = new AbortController();
  private readonly listeners = new Set<() => void>();
  /** Who made each page that a page view has told of. Not forgotten when the page is closed. */
  private readonly makers = new Map<PageId, Maker>();

  constructor(hooks: PoolHooks = { connect: openPageSocket, ask: askPage }) {
    this.hooks = hooks;
    const { signal } = this.stop;
    onWake(() => this.each((session) => session.wake()), signal);
    window.addEventListener("beforeunload", (event) => this.onUnload(event), { signal });
  }

  /** Calls back when a page is opened or closed. */
  subscribe(listener: () => void): () => void {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  }

  /** The session of a page that is open, or `null`. */
  get(page: PageId): Session | null {
    return this.entries.get(page)?.session ?? null;
  }

  private changed(): void {
    for (const listener of [...this.listeners]) listener();
  }

  private get sessions(): Session[] {
    return [...this.entries.values()].map(({ session }) => session);
  }

  /**
   * Somebody looks at the page: it stays open, and others see that somebody is there. Call `release`
   * when they look no more. The session may be another one later: ask `get`.
   */
  hold(workspace: WorkspaceId, page: PageId): { session: Session; release: () => void } {
    const entry = this.open(workspace, page);
    this.look(entry, 1);
    if (this.ahead?.page === page) this.forgetAhead();
    this.makeRoom();
    let held = true;
    const release = () => {
      if (!held) return;
      held = false;
      // The page may have been opened anew since: whoever looked at it looks at the new one.
      const now = this.entries.get(page);
      if (!now) return;
      this.look(now, -1);
      now.usedAt = this.use();
      if (isOver(now)) this.close(page);
      this.makeRoom();
    };
    return { session: entry.session, release };
  }

  /** The tab has heard who made the page. It decides what is offered of a page that is gone. */
  heard(page: PageId, maker: Maker): void {
    this.makers.set(page, maker);
  }

  /** One more looks at the page, or one less. Others see somebody while anybody does. */
  private look(entry: Entry, by: number): void {
    const before = entry.holders;
    entry.holders += by;
    if (before === 0 && entry.holders > 0) entry.seen = entry.session.attach();
    if (before > 0 && entry.holders === 0) entry.seen();
  }

  /**
   * Opens a page anew that has stopped because it could not be read, now that it can be again.
   * Whoever looks at it sees the new one. A page with work in it is left as it is: `false`.
   */
  reopen(workspace: WorkspaceId, page: PageId): boolean {
    const old = this.entries.get(page);
    if (old?.session.view.phase.is !== "stopped" || hasWork(old.session)) return false;
    const { holders } = old;
    this.close(page);
    this.look(this.open(workspace, page), holders);
    this.changed();
    return true;
  }

  /**
   * The person has dealt with what a stopped page holds unsaved: the offer of its document is put
   * away, and the page holds no work any more. An older offer of the same page, of a document that
   * was given up before, is another matter and stays. Nothing is done for a page that has not stopped.
   */
  putAway(page: PageId): void {
    const session = this.entries.get(page)?.session;
    if (session?.view.phase.is !== "stopped") return;
    board.closeOfferOf(page, session.document.clientID);
  }

  /** Somebody points at a link to the page. One such page at a time, and not for long. */
  prefetch(workspace: WorkspaceId, page: PageId): void {
    if (this.entries.has(page)) return;
    this.dropAhead();
    this.open(workspace, page);
    this.ahead = { page, timer: setTimeout(() => this.dropAhead(), PREFETCH_MS) };
    this.makeRoom();
  }

  private forgetAhead(): void {
    clearTimeout(this.ahead?.timer);
    this.ahead = null;
  }

  private dropAhead(): void {
    const page = this.ahead?.page;
    this.forgetAhead();
    if (page !== undefined && this.entries.get(page)?.holders === 0) this.close(page);
  }

  private use(): number {
    this.uses += 1;
    return this.uses;
  }

  private open(workspace: WorkspaceId, page: PageId): Entry {
    const known = this.entries.get(page);
    if (known && !isOver(known)) {
      known.usedAt = this.use();
      return known;
    }
    this.close(page);
    const session = new Session(workspace, page, {
      connect: this.hooks.connect,
      maker: () => this.makers.get(page) ?? "another",
      ask: () => this.hooks.ask(workspace, page),
      offer: (offer) => board.offer(offer),
      signedOut: sessionHasEnded,
    });
    const tell = () => {
      const { save, present } = session.view;
      board.tell(page, { save, present });
      if (!session.hasUnsent) board.stored(page, session.document.clientID);
      if (waitsForRoom(session)) this.makeRoom();
      // Not at once: the session is in the middle of what it does.
      if (isOver(entry)) queueMicrotask(() => this.forgetEnd(page, entry));
    };
    const entry: Entry = {
      session,
      holders: 0,
      usedAt: this.use(),
      seen: () => undefined,
      stop: () => stops.forEach((stop) => stop()),
    };
    const stops = [session.subscribe(tell), uploadsOf(session.document).subscribe(board.touch)];
    this.entries.set(page, entry);
    tell();
    this.changed();
    return entry;
  }

  /**
   * Closes a page that came to its end while nobody looked at it. Whoever opens it gets a new start,
   * and its screen would say what the old one had come to until then: that a page is damaged, say,
   * with the way to recover it, and after that that its text is being loaded.
   */
  private forgetEnd(page: PageId, entry: Entry): void {
    if (this.entries.get(page) === entry && isOver(entry)) this.close(page);
  }

  /** The pages that nobody looks at and that hold nothing of the person, used longest ago first. */
  private idle(): PageId[] {
    return [...this.entries]
      .filter(([page, { holders, session }]) => {
        return holders === 0 && !hasWork(session) && page !== this.ahead?.page;
      })
      .sort(([, a], [, b]) => a.usedAt - b.usedAt)
      .map(([page]) => page);
  }

  /**
   * Closes the pages that were used longest ago, down to as many as are kept. When the server has
   * no room for a page, because this account has too much open, none is kept for a quick way back:
   * closing one tells the pages that wait to try again.
   */
  private makeRoom(): void {
    const idle = this.idle();
    const isShort = this.sessions.some(waitsForRoom);
    const tooMany = isShort ? idle.length : Math.max(this.entries.size - WARM_PAGES, 0);
    for (const page of idle.slice(0, tooMany)) this.close(page);
  }

  private close(page: PageId): void {
    const entry = this.entries.get(page);
    if (!entry) return;
    this.entries.delete(page);
    if (entry.holders > 0) entry.seen();
    entry.stop();
    entry.session.close();
    board.forget(page);
    // The server may have room now for a page that it turned away.
    this.each((session) => {
      if (waitsForRoom(session)) session.wake();
    });
    this.changed();
  }

  private each(act: (session: Session) => void): void {
    for (const { session } of this.entries.values()) act(session);
  }

  private onUnload(event: BeforeUnloadEvent): void {
    if (isNoWork(this.work())) return;
    // The browser asks in its own words.
    event.preventDefault();
  }

  /** The same person has signed in again: every page goes on. */
  resume(): void {
    this.each((session) => session.resume());
  }

  /**
   * Somebody is about to be asked to sign in, and may be another person. Resolves when every offer
   * of unsent text has been closed by whoever sits there, or `null` when there is none.
   */
  beforeSignIn(): Promise<void> | null {
    // What was typed into a document that is given up is shown first, like everything else.
    this.each((session) => session.late.end());
    const open = () => board.offers().length > 0;
    if (!open()) return null;
    return new Promise((resolve) => {
      const stop = board.subscribe(() => {
        if (open()) return;
        stop();
        resolve();
      });
    });
  }

  /** How much this tab has that would be gone with its pages. */
  work(): UnsavedWork {
    return workOf(this.sessions);
  }

  /** The words among it, to be written down in case the tab goes. */
  words(): ReturnType<typeof wordsToKeep> {
    return wordsToKeep(this.sessions);
  }

  /**
   * Asks before something takes what is unsaved out of the browser, here or in the other tabs, and
   * waits while it may still be saved. This rejects with `KeptOpen` when the person stays.
   */
  leave(way: WayOut, elsewhere?: () => Promise<Elsewhere>): Promise<void> {
    return leaveWhenSaved(way, () => this.sessions, elsewhere);
  }

  /** Closes every page, as before signing out, once `leave` lets the person go. */
  async closeAll(elsewhere?: () => Promise<Elsewhere>): Promise<void> {
    await this.leave("sign_out", elsewhere);
    this.drop();
  }

  /** Closes every page without a question: the person at this browser is another one now. */
  drop(): void {
    this.forgetAhead();
    this.makers.clear();
    for (const page of [...this.entries.keys()]) this.close(page);
  }

  /** Ends the pool itself. */
  destroy(): void {
    this.drop();
    this.stop.abort();
  }
}
