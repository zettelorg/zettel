import { openPageSocket } from "@/api/page-socket";
import type { PageId, WorkspaceId } from "@/api/types";
import { onWake } from "@/lib/backoff";
import { sessionHasEnded } from "@/lib/session-end";

import { uploadsOf } from "../ui/files/uploads";
import { askPage } from "./ask";
import { board, isNoWork, KeptOpen, NO_WORK, type UnsavedWork, type UnsentPage } from "./board";
import type { PageAnswer } from "./machine";
import { type Connect, Session } from "./session";

/** How many pages are kept open at most, the ones on screen among them. */
export const WARM_PAGES = 5;
/** How long a page stays open that was opened because somebody pointed at a link to it. */
export const PREFETCH_MS = 15_000;
/** How often the wait before closing the pages looks whether everything is saved by now. */
export const LOOK_AGAIN_MS = 1000;
/** How long changes on their way get to arrive before closing the pages is asked about. */
export const SETTLE_MS = 2000;

/**
 * Whether a page has work of the person that would be gone with it: it is then never closed to make
 * room, and the browser asks before the tab is closed. This is the one place that says what such work
 * is: changes that the server has not stored, and files on their way to the page. A file goes on
 * when its page is left, and its answer is written into the document, which has to be there then.
 */
function hasWork(session: Session): boolean {
  return session.hasUnsent || uploadsOf(session.document).pending() > 0;
}

/**
 * Whether a page that nobody looks at has come to its end: it has stopped, and holds nothing of the
 * person. Whoever opens that page again gets a new start, and not the old end.
 */
function isOver({ session, holders }: Entry): boolean {
  return holders === 0 && session.view.phase.is === "stopped" && !hasWork(session);
}

export interface PoolHooks {
  connect: Connect;
  ask: (workspace: WorkspaceId, page: PageId) => Promise<PageAnswer>;
}

interface Entry {
  session: Session;
  /** How many page views show it. */
  holders: number;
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

  /** How many pages are open. */
  get size(): number {
    return this.entries.size;
  }

  has(page: PageId): boolean {
    return this.entries.has(page);
  }

  /** Whether any page has changes that the server has not stored. */
  get hasUnsent(): boolean {
    return [...this.entries.values()].some(({ session }) => session.hasUnsent);
  }

  /** A page view shows the page. Call `release` when it does no more. */
  hold(workspace: WorkspaceId, page: PageId): { session: Session; release: () => void } {
    const entry = this.open(workspace, page);
    entry.holders += 1;
    if (this.ahead?.page === page) this.forgetAhead();
    this.makeRoom();
    let held = true;
    const release = () => {
      if (!held) return;
      held = false;
      entry.holders -= 1;
      entry.usedAt = this.use();
      if (isOver(entry)) this.close(page);
      this.makeRoom();
    };
    return { session: entry.session, release };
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
      ask: () => this.hooks.ask(workspace, page),
      offer: (offer) => board.offer(offer),
      signedOut: sessionHasEnded,
    });
    const tell = () => {
      const { save, present } = session.view;
      board.tell(page, { save, present });
      if (!session.hasUnsent) board.stored(page, session.document.clientID);
    };
    const entry: Entry = { session, holders: 0, usedAt: this.use(), stop: session.subscribe(tell) };
    this.entries.set(page, entry);
    tell();
    this.changed();
    return entry;
  }

  /** Closes the pages that were used longest ago, down to as many as are kept. */
  private makeRoom(): void {
    const idle = [...this.entries]
      .filter(([page, { holders, session }]) => {
        return holders === 0 && !hasWork(session) && page !== this.ahead?.page;
      })
      .sort(([, a], [, b]) => a.usedAt - b.usedAt);
    const tooMany = this.entries.size - WARM_PAGES;
    for (const [page] of idle.slice(0, Math.max(tooMany, 0))) this.close(page);
  }

  private close(page: PageId): void {
    const entry = this.entries.get(page);
    if (!entry) return;
    this.entries.delete(page);
    entry.stop();
    entry.session.close();
    board.forget(page);
    this.changed();
  }

  private each(act: (session: Session) => void): void {
    for (const { session } of this.entries.values()) act(session);
  }

  private onUnload(event: BeforeUnloadEvent): void {
    if (![...this.entries.values()].some(({ session }) => hasWork(session))) return;
    // The browser asks in its own words.
    event.preventDefault();
  }

  /** The same person has signed in again: every page goes on. */
  resume(): void {
    this.each((session) => session.resume());
  }

  /**
   * Somebody is about to be asked to sign in. Resolves when the person has closed every offer of what
   * is unsent, or `null` when there is nothing to offer.
   */
  beforeSignIn(): Promise<void> | null {
    this.each((session) => session.offerBeforeSignIn());
    const open = () => board.offers().some(({ why }) => why === "signed_out");
    if (!open()) return null;
    return new Promise((resolve) => {
      const stop = board.subscribe(() => {
        if (open()) return;
        stop();
        resolve();
      });
    });
  }

  private unsent(): UnsentPage[] {
    return [...this.entries.values()].flatMap(({ session }) => {
      const { unsent } = session;
      return unsent === null ? [] : [{ page: session.page, ...unsent }];
    });
  }

  private uploads(): number {
    const pending = ({ session }: Entry) => uploadsOf(session.document).pending();
    return [...this.entries.values()].reduce((sum, entry) => sum + pending(entry), 0);
  }

  /** How much this tab has that would be gone with its pages. */
  work(): UnsavedWork {
    return { pages: this.unsent().length, uploads: this.uploads() };
  }

  /** Resolves when nothing of this tab is unsent any more, or after a while. */
  private settle(): Promise<void> {
    return new Promise((resolve) => {
      const stops: (() => void)[] = [];
      const done = () => {
        clearTimeout(timer);
        for (const stop of stops) stop();
        resolve();
      };
      const timer = setTimeout(done, SETTLE_MS);
      const look = () => {
        if (!this.hasUnsent) done();
      };
      this.each((session) => stops.push(session.subscribe(look)));
      look();
    });
  }

  /**
   * Shows what is not saved, here and in the other tabs, and looks again every second. Resolves with
   * `true` when everything is saved or the person says to go all the same, `false` when they stay.
   */
  private waitToLeave(first: UnsavedWork, elsewhere: () => Promise<UnsavedWork>): Promise<boolean> {
    return new Promise((resolve) => {
      let timer: ReturnType<typeof setTimeout> | undefined;
      let isOver = false;
      const decide = (leave: boolean) => {
        if (isOver) return;
        isOver = true;
        clearTimeout(timer);
        board.setLeaving(null);
        resolve(leave);
      };
      const show = (there: UnsavedWork) => {
        board.setLeaving({
          unsent: this.unsent(),
          uploads: this.uploads(),
          elsewhere: there,
          decide,
        });
        timer = setTimeout(() => void look(), LOOK_AGAIN_MS);
      };
      const look = async () => {
        const there = await elsewhere();
        if (isOver) return;
        if (isNoWork(this.work()) && isNoWork(there)) decide(true);
        else show(there);
      };
      show(first);
    });
  }

  /**
   * Closes every page, as before signing out, once nothing is unsaved: neither here nor where
   * `elsewhere` looks, which is the other tabs of the browser. Changes on their way get a moment.
   * What is not saved then is shown, with the wait for it, and the person decides: this rejects
   * with `KeptOpen` when they stay.
   */
  async closeAll(
    elsewhere: () => Promise<UnsavedWork> = () => Promise.resolve(NO_WORK),
  ): Promise<void> {
    if (this.hasUnsent) await this.settle();
    const there = await elsewhere();
    const isSaved = isNoWork(this.work()) && isNoWork(there);
    if (!isSaved && !(await this.waitToLeave(there, elsewhere))) throw new KeptOpen();
    this.drop();
  }

  /** Closes every page without a question: the person at this browser is another one now. */
  drop(): void {
    this.forgetAhead();
    for (const page of [...this.entries.keys()]) this.close(page);
  }

  /** Ends the pool itself. */
  destroy(): void {
    this.drop();
    this.stop.abort();
  }
}
