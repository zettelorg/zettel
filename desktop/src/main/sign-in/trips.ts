/**
 * The sign-ins that are under way in the browser of the system: one at most for each window of a server.
 *
 * One begins for a press of a person on the server's own page. The app then listens for one answer, opens
 * the browser, and waits. It is over with the answer, when it has taken too long, when the page says that
 * nobody waits any more, and when the window shows another page or is gone. What is over listens to nobody:
 * an answer that comes later finds nobody there, and its code is worth nothing to anybody else.
 */
import type { ExternalLink } from "../../shared/links.ts";
import type { ServerPath } from "../../shared/bridge.ts";

import type { ServerWindow } from "../windows.ts";

import type { Claim } from "./claim.ts";
import type { Listener, Told } from "./listener.ts";
import {
  NOBODY_KNOWS,
  refusedFor,
  TOOK_TOO_LONG,
  type End,
  type SignInRequest,
} from "./request.ts";
import { Secrets } from "./secrets.ts";

/**
 * How long the app waits after it has opened the browser. The server gives the whole way ten minutes and
 * the code at its end one more, so nobody finds the app gone who was in time for the server.
 */
export const PATIENCE_MS = 11 * 60 * 1000;

/** What a trip needs of the rest of the app, and of the system. */
export interface Means {
  listen(state: string, tell: (told: Told) => void): Promise<Listener>;
  /** Hands an address to the browser of the system. */
  open(link: ExternalLink): void;
  /** Exchanges a code for a session, in the session of this window. It fails when `signal` says so. */
  claim(window: ServerWindow, claim: Claim, signal: AbortSignal): Promise<End>;
  /** Has the page of a window go to another one of its server, and brings the window up. */
  goOn(window: ServerWindow, at: ServerPath): void;
  /** Says what went wrong here, which no page can say. */
  complain(what: string, error: unknown): void;
}

/** One sign-in, from the press to its end. */
class Trip {
  readonly request: SignInRequest;
  readonly #window: ServerWindow;
  readonly #means: Means;
  readonly #ended: (end: End) => void;
  readonly #secrets = new Secrets();
  readonly #over = new AbortController();
  #listener: Listener | null = null;
  #link: ExternalLink | null = null;
  #timer: NodeJS.Timeout | undefined;
  #heard = false;

  /** `ended` is told how this ended by itself, once, and never after `stop`. */
  constructor(
    window: ServerWindow,
    request: SignInRequest,
    means: Means,
    ended: (end: End) => void,
  ) {
    this.#window = window;
    this.request = request;
    this.#means = means;
    this.#ended = ended;
  }

  async begin(): Promise<void> {
    const { challenge, state } = this.#secrets;
    const listener = await this.#means.listen(state, (told) => {
      this.#hear(told).catch((error: unknown) => {
        this.#fail("a sign-in in the browser", error);
      });
    });
    if (this.#over.signal.aborted) {
      listener.close();
      return;
    }
    this.#listener = listener;
    this.#link = this.request.inBrowser({ challenge, state, port: listener.port });
    this.open();
  }

  /** Opens the browser, or opens it once more: at the same address, for the same answer. */
  open(): void {
    // Not while the system is still asked for a port: the browser is opened as soon as there is one. And not
    // once the answer is here.
    if (this.#link === null || this.#heard) return;
    clearTimeout(this.#timer);
    this.#timer = setTimeout(() => {
      this.#end(TOOK_TOO_LONG);
    }, PATIENCE_MS);
    this.#means.open(this.#link);
  }

  /** Nobody waits for this any more. Whatever is on its way is called off. */
  stop(): void {
    clearTimeout(this.#timer);
    this.#listener?.close();
    this.#over.abort();
  }

  #fail(what: string, error: unknown): void {
    if (this.#over.signal.aborted) return;
    this.#means.complain(what, error);
    this.#end(NOBODY_KNOWS);
  }

  #end(end: End): void {
    if (this.#over.signal.aborted) return;
    this.stop();
    this.#ended(end);
  }

  async #hear(told: Told): Promise<void> {
    if (this.#over.signal.aborted) return;
    this.#heard = true;
    clearTimeout(this.#timer);
    if (told.kind === "error") {
      this.#answered(refusedFor(told.why));
      return;
    }
    const { signal } = this.#over;
    const claim = {
      purpose: this.request.purpose,
      code: told.code,
      verifier: this.#secrets.verifier,
    };
    this.#answered(await this.#means.claim(this.#window, claim, signal));
  }

  /** The browser has its page by now, or is about to get it: nothing is cut off. */
  #answered(end: End): void {
    if (this.#over.signal.aborted) return;
    this.#over.abort();
    this.#ended(end);
  }
}

export class Trips {
  readonly #means: Means;
  readonly #under = new Map<ServerWindow, Trip>();

  constructor(means: Means) {
    this.#means = means;
  }

  /**
   * The page of a window asks for this. The browser is opened for a press of the person on that page, which
   * this uses up, as for every other address. A page that asks by itself gets nothing.
   */
  begin(window: ServerWindow, request: SignInRequest): void {
    if (!window.inputs.letsPage()) return;
    const before = this.#under.get(window);
    if (before?.request.is(request) === true) {
      before.open();
      return;
    }
    before?.stop();
    const trip = new Trip(window, request, this.#means, (end) => {
      this.#under.delete(window);
      const at = request.after(end);
      if (at !== null) this.#means.goOn(window, at);
    });
    this.#under.set(window, trip);
    trip.begin().catch((error: unknown) => {
      if (this.#under.get(window) !== trip) return;
      this.#means.complain("a port for the answer of the browser", error);
      this.stop(window);
      const at = request.after(NOBODY_KNOWS);
      if (at !== null) this.#means.goOn(window, at);
    });
  }

  /** The person does not wait any more, or the window shows another page, or it is gone. */
  stop(window: ServerWindow): void {
    this.#under.get(window)?.stop();
    this.#under.delete(window);
  }
}
