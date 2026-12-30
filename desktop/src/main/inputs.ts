/**
 * What a person pressed in a window, and whose press it is. An address goes to the system's browser only
 * for a press on the page of the window itself, and one press lets one address out.
 *
 * Two witnesses have to agree. This process sees every press in the window before any page does, and cannot
 * tell where in the window it landed. The page of the window, in the script that runs before it, sees the
 * presses on its own document, and a frame is another document: a press inside a frame is none of the
 * page's. So a press counts once the page has said that it was pressed, and only if this process saw a
 * press that no page has spoken for yet. A frame that nobody pressed anything for opens nothing, and
 * neither does a frame that somebody did press: its press is not the page's. What each of the two gets of
 * a press, for every way to press, is one table (`shared/presses.ts`).
 *
 * There is one press at most, the last one. The next press that this process sees ends it, whoever that
 * press was on, and so does a new page in the window. A press that the browser takes back from the page,
 * as when a finger scrolls, keeps no link. Nothing here asks what time it is.
 */
import type { ExternalLink } from "../shared/links.ts";
import { isSeen } from "../shared/presses.ts";

import type { Asker } from "./navigation.ts";

/** An input as the browser reports it to the main process, before the page has heard of it. */
export interface Input {
  readonly type: string;
  /** A key that is held down says the same thing again and again. */
  readonly repeated: boolean;
}

/** Whether an input is somebody deciding something: a button of the mouse, a key, a finger going down. */
export function isPress({ type, repeated }: Input): boolean {
  return isSeen(type) && !repeated;
}

/**
 * Who asks for an address to be opened outside the app: the page of the window or a frame in it, which
 * are known when one of them sent a message or began a navigation, or `unknown` for whoever asked for a
 * new window. The browser tells the address of such a window and not who asked.
 */
export type Asked = Asker | "unknown";

/**
 * What is known of the last press in a window.
 *
 * - `none`: nothing was pressed, or what was pressed has been used or is over.
 * - `seen`: this process saw a press, and no page has said that it was on it. It may be a frame's.
 * - `pressed`: the page said that the press was on it, and on which link, if it was on one. No address
 *   has used it yet.
 */
type Last =
  | { readonly kind: "none" }
  | { readonly kind: "seen" }
  | { readonly kind: "pressed"; readonly link: ExternalLink | null };

const NONE: Last = { kind: "none" };

/** The inputs of one window. */
export class Inputs {
  #last: Last = NONE;

  /**
   * A person pressed something in this window: the page, or a frame in it. A press before it that nothing
   * used is over: the person has gone on to something else.
   */
  saw(): void {
    this.#last = { kind: "seen" };
  }

  /**
   * The page of the window says that a person pressed something on it, and the link that it was on. It is
   * believed for a press that this process saw and that no page has spoken for: one press is one word.
   */
  onPage(link: ExternalLink | null): void {
    if (this.#last.kind === "seen") this.#last = { kind: "pressed", link };
  }

  /**
   * The page says that the browser took its press back, as for a finger that scrolls: no click comes of it. The
   * press stays the page's, and the link that it was on is nobody's to follow. This takes a link away and
   * gives nothing, so the page is believed without a second witness.
   */
  tookBack(): void {
    if (this.#last.kind === "pressed") this.#last = { kind: "pressed", link: null };
  }

  /** The window shows another page now. A press on the page before it is nothing to this one. */
  left(): void {
    this.#last = NONE;
  }

  /**
   * Whether this address may go outside now, for who asks. If so, the press is used up by it.
   *
   * The page may send any address for its press. A frame may send none. And where nobody knows who asks,
   * the address itself is the proof: it goes only if it is the link that the person pressed on the page, so
   * a frame that asks at the same moment gets nothing but what the person chose.
   */
  lets(link: ExternalLink, asked: Asked): boolean {
    const last = this.#last;
    if (last.kind !== "pressed" || !Inputs.#covers(last.link, link, asked)) return false;
    this.#last = NONE;
    return true;
  }

  /**
   * The same for the page itself, about an address that the app writes and has not written yet: that of a
   * sign-in in the browser (`sign-in/trips.ts`).
   */
  letsPage(): boolean {
    const was = this.#last.kind === "pressed";
    if (was) this.#last = NONE;
    return was;
  }

  static #covers(pressed: ExternalLink | null, link: ExternalLink, asked: Asked): boolean {
    switch (asked) {
      case "page":
        return true;
      case "frame":
        return false;
      case "unknown":
        return pressed?.href === link.href;
    }
  }
}
