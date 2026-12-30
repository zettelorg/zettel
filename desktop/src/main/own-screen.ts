/**
 * The screen that chooses a server, as a page that has to come into its window. It is a page of the app's
 * own, and nothing is expected to stand between the two. If it does not load all the same, the window
 * shows nothing, and nothing in it leads on.
 *
 * So the app loads it once more by itself, a few times at most. Those loads come one right after the other,
 * and what stood in the way of the first may stand there for the last as well. After them the app says so
 * to the person, and loads the screen again whenever somebody asks for it.
 */

/** How often the screen is loaded once more by itself, when it did not load. */
export const TRIES = 2;

/** What the screen needs of the window that it is in. */
export interface ItsWindow {
  /** Begins a load of the screen. */
  readonly load: () => void;
  /** Says to the person that no load came through, with what the last one said. */
  readonly gaveUp: (said: string) => void;
}

/** The app goes on loading the screen by itself, or it has stopped and waits for somebody to ask. */
type State = { readonly kind: "trying"; readonly left: number } | { readonly kind: "given up" };

export class OwnScreen {
  readonly #window: ItsWindow;
  #state: State = { kind: "trying", left: TRIES };

  constructor(window: ItsWindow) {
    this.#window = window;
  }

  /** A load of the screen did not come through. */
  failed(said: string): void {
    const state = this.#state;
    if (state.kind === "given up") return;
    if (state.left === 0) {
      this.#state = { kind: "given up" };
      this.#window.gaveUp(said);
      return;
    }
    this.#state = { kind: "trying", left: state.left - 1 };
    this.#window.load();
  }

  /**
   * Somebody asks for the screen. It stays as it is, because somebody may be typing an address in it: only
   * one that the app has stopped loading is loaded again, with as many tries as the first time.
   */
  wanted(): void {
    if (this.#state.kind !== "given up") return;
    this.#state = { kind: "trying", left: TRIES };
    this.#window.load();
  }
}
