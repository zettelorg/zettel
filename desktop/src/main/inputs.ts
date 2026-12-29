/**
 * What a person did in a window, counted. An address goes to the system's browser only for an input that
 * came after the last address that went: one press or one key, at most one address. A page that asks a
 * hundred times after one press opens one tab, and a frame that nobody pressed anything for opens none.
 *
 * It is a count and no clock: an input does not grow old, and nothing here asks what time it is.
 */

/** An input as the browser reports it to the main process, before the page has heard of it. */
export interface Input {
  readonly type: string;
  /** A key that is held down says the same thing again and again. */
  readonly repeated: boolean;
}

/** The inputs that are somebody deciding something: a button of the mouse, a key, a tap of a finger. */
const DECIDES: ReadonlySet<string> = new Set(["mouseDown", "keyDown", "rawKeyDown", "gestureTap"]);

export function isPress({ type, repeated }: Input): boolean {
  return DECIDES.has(type) && !repeated;
}

/** The inputs of one window. */
export class Inputs {
  #seen = 0;
  #spent = 0;

  /** A person pressed something in this window. */
  saw(): void {
    this.#seen += 1;
  }

  /**
   * Whether an address may go outside now. If so, every input so far is used up by it: one input is told
   * of more than once, by the mouse and by what the page makes of it, and all of that is one press.
   */
  take(): boolean {
    if (this.#seen === this.#spent) return false;
    this.#spent = this.#seen;
    return true;
  }
}
