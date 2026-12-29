/**
 * What a person pressed in a window, and whose press it is. An address goes to the system's browser only
 * for a press on the page of the window itself, and one press lets one address out.
 *
 * Two witnesses have to agree. This process sees every press in the window before any page does, and cannot
 * tell where in the window it landed. The page of the window, in the script that runs before it, sees the
 * presses on its own document, and a frame is another document: a press inside a frame is none of the
 * page's. So a press counts once the page has said that it was pressed, and only if this process saw a
 * press that no page has spoken for yet. A frame that nobody pressed anything for opens nothing, and
 * neither does a frame that somebody did press: its press is not the page's.
 *
 * It is a count and no clock: a press does not grow old, and nothing here asks what time it is.
 */
import type { ExternalLink } from "../shared/links.ts";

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

/**
 * Who asks for an address to be opened outside the app.
 *
 * - `page`: the page of the window, which is known: it sent the message, or it began the navigation.
 * - `frame`: a frame in the page, which is known in the same way.
 * - `unknown`: whoever asked for a new window. The browser tells the address and not who asked.
 */
export type Asked = "page" | "frame" | "unknown";

/** A press on the page that no address has used yet, and the link it was on, if it was on one. */
interface Press {
  readonly link: ExternalLink | null;
}

/** The inputs of one window. */
export class Inputs {
  /** The presses in the window that this process saw. */
  #seen = 0;
  /** How many of them were there when the page last spoke of one. */
  #answered = 0;
  #press: Press | null = null;

  /** A person pressed something in this window: the page, or a frame in it. */
  saw(): void {
    this.#seen += 1;
  }

  /**
   * The page of the window says that a person pressed something on it, and the link that it was on. It is
   * believed for a press that this process saw and that no page has spoken for: one press is told of more
   * than once here, by the mouse and by what the browser makes of it, and all of that is one press.
   */
  onPage(link: ExternalLink | null): void {
    if (this.#answered === this.#seen) return;
    this.#answered = this.#seen;
    this.#press = { link };
  }

  /**
   * Whether this address may go outside now, for who asks. If so, the press is used up by it.
   *
   * The page may send any address for its press. A frame may send none. And where nobody knows who asks,
   * the address itself is the proof: it goes only if it is the link that the person pressed on the page, so
   * a frame that asks at the same moment gets nothing but what the person chose.
   */
  lets(link: ExternalLink, asked: Asked): boolean {
    const press = this.#press;
    if (press === null || !Inputs.#covers(press, link, asked)) return false;
    this.#press = null;
    return true;
  }

  static #covers(press: Press, link: ExternalLink, asked: Asked): boolean {
    switch (asked) {
      case "page":
        return true;
      case "frame":
        return false;
      case "unknown":
        return press.link?.href === link.href;
    }
  }
}
