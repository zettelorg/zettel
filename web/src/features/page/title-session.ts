import {
  isSettled,
  shownTitle,
  titleStep,
  untouched,
  type Save,
  type Step,
  type TitleEvent,
  type TitleState,
  type Unsaved,
} from "./title-draft";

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
   * saved, or when nobody knows. `signal` lets a request go that nobody waits for any longer.
   */
  send: (save: Save, signal: AbortSignal) => Promise<string>;
  failure: (error: unknown) => Failure;
  tell: (told: Told) => void;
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
  /** The requests that are on their way, by the number of their save. */
  readonly #requests = new Map<number, AbortController>();
  #state: TitleState;
  #timer: ReturnType<typeof setTimeout> | undefined;
  #ended = false;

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
    this.#apply({ type: "flush", now: Date.now() });
  }

  /** The window is hidden, closed, reloaded or left for another site. */
  hide(): void {
    this.#apply({ type: "hide", now: Date.now() });
  }

  /** The screen with the field is left for another, or the field is taken away. */
  leave(): void {
    this.#apply({ type: "leave", now: Date.now() });
  }

  /** A screen shows the field, again or for the first time. */
  join(): void {
    this.#apply({ type: "join" });
  }

  /** The server's title changed. */
  serverChanged(title: string): void {
    this.#apply({ type: "server", title });
  }

  /** Somebody else's title stands in the way, and the person says that theirs is to replace it. */
  insist(): void {
    this.#apply({ type: "insist", now: Date.now() });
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
    this.#arm();
    this.#act(step);
    for (const listener of [...this.#listeners]) listener();
  }

  /** Does what a step asks for besides the new state. */
  #act({ save, replaced, unsaved, abandoned }: Step): void {
    if (abandoned !== null) this.#requests.get(abandoned)?.abort();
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
        this.#apply({ type: "saved", id, title: answer, now: Date.now() });
      },
      (error: unknown) => {
        this.#requests.delete(id);
        this.#apply(this.#failed(id, this.#options.failure(error)));
      },
    );
  }

  #failed(id: number, failure: Failure): TitleEvent {
    const now = Date.now();
    switch (failure.kind) {
      case "lost":
        return { type: "failed", id, lost: true, why: "", now };
      case "refused":
        return { type: "failed", id, lost: false, why: failure.why, now };
      case "taken":
        return { type: "taken", id, theirs: failure.theirs, now };
    }
  }
}
