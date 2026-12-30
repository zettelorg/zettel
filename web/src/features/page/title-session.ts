import type { UnsavedTitle } from "@/features/tree";

import { titleStep } from "./title-draft";
import { unsavedIn } from "./title-kept";
import {
  isSettled,
  shownTitle,
  untouched,
  type Save,
  type Step,
  type TitleEvent,
  type TitleState,
  type Unsaved,
} from "./title-state";

/** What a session tells the person, where the field cannot. */
export type Told =
  /** The title that was just saved replaced one somebody else gave the page meanwhile. */
  | { what: "replaced"; theirs: string }
  /** A typed title could not be saved, and its field is gone: here it is, to keep. */
  | ({ what: "unsaved" } & Unsaved);

/** What a save that failed was. */
export type Failure =
  /** No answer came: nobody knows whether the title was saved. */
  | { kind: "lost" }
  /** The server said no, with its reason in a sentence. */
  | { kind: "refused"; why: string }
  /** The server said no because `theirs` stands there, which the save did not know of. */
  | { kind: "taken"; theirs: string };

/** What a title needs of the app around it. */
export interface TitleSessionOptions {
  /**
   * Sends a title, and answers with what the server made of it. It rejects when the title was not
   * saved, or when nobody knows, which includes that the server stayed silent for too long.
   * `signal` lets the request go when the person it was typed by is gone.
   */
  send: (save: Save, signal: AbortSignal) => Promise<string>;
  failure: (error: unknown) => Failure;
  tell: (told: Told) => void;
  /** Keeps what is typed and not saved in the browser, or forgets it with `null`. */
  keep: (unsaved: UnsavedTitle | null) => void;
}

/**
 * The title of one page from the first key until it is saved, or handed back: it runs the rules
 * of `titleStep` against the clock and the server. It is no part of a component, and is kept by
 * `Kept` for as long as it has something to finish: the screen may be left meanwhile, and the
 * same session is found again by the screen that comes back.
 */
export class TitleSession {
  readonly #options: TitleSessionOptions;
  readonly #listeners = new Set<() => void>();
  /** The requests that are on their way, by the number of their save: to let them go at the end. */
  readonly #requests = new Map<number, AbortController>();
  #state: TitleState;
  #timer: ReturnType<typeof setTimeout> | undefined;
  #ended = false;
  /** Whether the browser keeps something of this session that is to be forgotten once it is saved. */
  #isKept = false;

  /** `server` is the title as the server has it now. `serverChanged` says when it changes. */
  constructor(server: string, options: TitleSessionOptions) {
    this.#state = untouched(server);
    this.#options = options;
  }

  subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  state = (): TitleState => this.#state;

  /** What the field shows. */
  shown = (): string => shownTitle(this.#state);

  /** Nothing typed that is not saved, and nothing on its way. */
  settled = (): boolean => isSettled(this.#state);

  /** The field's text changed. */
  typed(text: string): void {
    this.#apply({ type: "typed", text, now: Date.now() });
  }

  /** An input method started or finished putting a character together. */
  composing(on: boolean): void {
    this.#apply({ type: "composing", on, now: Date.now() });
  }

  /** The field was left, Enter was pressed, or the person asked to try again. */
  flush(): void {
    this.#apply({ type: "flush" });
  }

  /** The window is hidden, closed, reloaded or left for another site. */
  hide(): void {
    this.#apply({ type: "hide" });
  }

  /** The screen with the field is left for another, or the field is taken away. */
  leave(): void {
    this.#apply({ type: "leave" });
  }

  /** A screen shows the field, again or for the first time. */
  join(): void {
    this.#apply({ type: "join" });
  }

  /**
   * What the browser has kept of an earlier session, `null` for nothing. The field shows it again
   * and it is sent, unless the server has it by now, or somebody types already.
   */
  restore(unsaved: UnsavedTitle | null): void {
    if (this.#ended || unsaved === null || !this.settled()) return;
    this.#apply({ type: "restored", unsaved });
    if (this.settled()) this.#options.keep(null);
  }

  /** The server's title changed. */
  serverChanged(title: string): void {
    this.#apply({ type: "server", title });
  }

  /** Somebody else's title stands in the way, and the person says that theirs is to replace it. */
  insist(): void {
    this.#apply({ type: "insist" });
  }

  /** Somebody else's title stands in the way, and the person lets it stand. */
  giveWay(): void {
    this.#apply({ type: "yield" });
  }

  /**
   * The person this was typed by is no longer the one at this browser. From now on nothing is
   * sent and nothing is told, whatever happens: what is on its way is let go, and what is in the
   * field stays there, for a page that is about to be replaced.
   */
  end(): void {
    this.#ended = true;
    clearTimeout(this.#timer);
    for (const request of this.#requests.values()) request.abort();
    this.#requests.clear();
  }

  #apply(event: TitleEvent): void {
    if (this.#ended) return;
    const step = titleStep(this.#state, event);
    if (step.state === this.#state && step.save === null) return;
    this.#state = step.state;
    this.#keep(step.unsaved !== null);
    this.#arm();
    this.#act(step);
    for (const listener of [...this.#listeners]) listener();
  }

  /**
   * The browser keeps what is not saved with every change, so that neither a reload nor a window that
   * goes takes it. A title that was handed back stays kept: it is in the field again when the page
   * is opened the next time.
   */
  #keep(handedBack: boolean): void {
    const unsaved = unsavedIn(this.#state);
    if (unsaved !== null || (this.#isKept && !handedBack)) this.#options.keep(unsaved);
    this.#isKept = unsaved !== null;
  }

  /** Does what a step asks for besides the new state. */
  #act({ save, replaced, unsaved }: Step): void {
    if (save !== null) this.#send(save);
    if (replaced !== null) this.#options.tell({ what: "replaced", theirs: replaced });
    if (unsaved !== null) this.#options.tell({ what: "unsaved", ...unsaved });
  }

  /** Wakes the rules up when the clock is due. */
  #arm(): void {
    clearTimeout(this.#timer);
    const { due } = this.#state;
    if (due === null) return;
    this.#timer = setTimeout(
      () => {
        // A timer may ring a moment before its time by the other clock: it rang for `due`.
        this.#apply({ type: "tick", now: Math.max(Date.now(), due) });
      },
      Math.max(0, due - Date.now()),
    );
  }

  #send(save: Save): void {
    const { id } = save;
    const request = new AbortController();
    this.#requests.set(id, request);
    this.#options.send(save, request.signal).then(
      (answer) => {
        this.#requests.delete(id);
        this.#apply({ type: "saved", id, title: answer });
      },
      (error: unknown) => {
        this.#requests.delete(id);
        this.#apply(this.#failed(id, this.#options.failure(error)));
      },
    );
  }

  #failed(id: number, failure: Failure): TitleEvent {
    switch (failure.kind) {
      case "lost":
        return { type: "failed", id, lost: true, why: "" };
      case "refused":
        return { type: "failed", id, lost: false, why: failure.why };
      case "taken":
        return { type: "taken", id, theirs: failure.theirs };
    }
  }
}
