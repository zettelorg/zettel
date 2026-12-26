import {
  singleLine,
  titleStep,
  untouched,
  type Save,
  type TitleEvent,
  type TitleState,
} from "./title-draft";

/** What a title needs of the app around it. */
export interface TitleSessionOptions {
  /** Sends a title. It rejects when the title was not saved, or when nobody knows. */
  rename: (title: string) => Promise<unknown>;
  /** Whether a failure leaves open what the server did: no answer came, as opposed to a refusal. */
  lost: (error: unknown) => boolean;
  /** The title that was just saved replaced one somebody else gave the page meanwhile. */
  replaced: (theirs: string) => void;
}

/**
 * The title of one page while it is on the screen, and a little longer: it runs the rules of
 * `titleStep` against the clock and the server. It is no part of a component, because a title
 * that is on its way when the page is left must still be followed by what was typed after it.
 */
export class TitleSession {
  readonly #options: TitleSessionOptions;
  readonly #listeners = new Set<() => void>();
  #state: TitleState = untouched;
  #server: string;
  #timer: ReturnType<typeof setTimeout> | undefined;

  /** `server` is the title as the server has it now. `serverChanged` says when it changes. */
  constructor(server: string, options: TitleSessionOptions) {
    this.#server = server;
    this.#options = options;
  }

  subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  state = (): TitleState => this.#state;

  /** The field's text changed. */
  typed(text: string): void {
    this.#apply({ type: "typed", text: singleLine(text), server: this.#server, now: Date.now() });
  }

  /** An input method started or finished putting a character together. */
  composing(on: boolean): void {
    this.#apply({ type: "composing", on, now: Date.now() });
  }

  /** The field was left, Enter was pressed, or the person asked to try again. */
  flush(): void {
    this.#apply({ type: "flush", server: this.#server });
  }

  /** The page is left, or the window is. */
  leave(): void {
    this.#apply({ type: "leave", server: this.#server });
  }

  /** The server's title changed. */
  serverChanged(title: string): void {
    this.#server = title;
    this.#apply({ type: "server", title });
  }

  #apply(event: TitleEvent): void {
    const { state, save } = titleStep(this.#state, event);
    if (state === this.#state && save === null) return;
    this.#state = state;
    this.#arm();
    if (save !== null) this.#send(save);
    for (const listener of this.#listeners) listener();
  }

  /** Wakes the rules up when the draft is due. */
  #arm(): void {
    clearTimeout(this.#timer);
    const { due } = this.#state;
    if (due === null) return;
    this.#timer = setTimeout(
      () => {
        // A timer may ring a moment before its time by the other clock: it rang for `due`.
        this.#apply({ type: "tick", server: this.#server, now: Math.max(Date.now(), due) });
      },
      Math.max(0, due - Date.now()),
    );
  }

  #send({ title, over }: Save): void {
    this.#options.rename(title).then(
      () => {
        if (over !== null) this.#options.replaced(over);
        this.#apply({ type: "saved" });
      },
      (error: unknown) => {
        this.#apply({ type: "failed", lost: this.#options.lost(error) });
      },
    );
  }
}
