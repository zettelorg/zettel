/**
 * What a page of the chosen server may ask of the shell, and the rules for what it hands over.
 *
 * The page is read as an enemy: every value is checked here, once in the page's own process before it is
 * sent and once more in the main process, which is the check that counts. Both call these functions, so
 * there is one copy of each rule.
 */
import { ExternalLink, LONGEST_ADDRESS } from "./links.ts";

/** `window.zettelDesktop`. Exactly these four members, and nothing else, ever. */
export interface ZettelDesktop {
  /** The version of the shell. */
  readonly version: string;
  /** Shows a notification. `path` is a path of this server, opened when it is pressed. */
  notify(notice: { title: string; body: string; tag: string; path: string }): void;
  /** The number on the icon. 0 takes it away. */
  setUnread(count: number): void;
  /** Opens an `http`, `https` or `mailto` address in the system's browser. */
  openExternal(url: string): void;
}

/** The names of the members, for whoever has to compare them with what a page sees. */
export const MEMBERS = [
  "version",
  "notify",
  "setUnread",
  "openExternal",
] as const satisfies readonly (keyof ZettelDesktop)[];

/**
 * The channels from a page's process to the main one. Each carries one value, one way. The first three are
 * the page's own asking, through the bridge. The last two are none of the page's: the script that runs
 * before a page says on them what a person pressed on that page, and that the browser took a press back
 * (`preload/presses.ts`).
 */
export const CHANNELS = {
  notify: "zettel:notify",
  unread: "zettel:unread",
  open: "zettel:open",
  pressed: "zettel:pressed",
  tookBack: "zettel:took-back",
} as const;

/**
 * The one channel the other way: the main process asks the server's own page to go to another of its
 * pages, by a path. The page goes itself, so that its request says who asked.
 */
export const TO_PAGE = { go: "zettel:go" } as const;

/** How the main process tells a page's process which server it belongs to, and its own version. */
export const ARGUMENTS = { server: "--zettel-server=", version: "--zettel-version=" } as const;

export const LIMITS = {
  title: 120,
  body: 600,
  tag: 120,
  address: LONGEST_ADDRESS,
  unread: 99_999,
} as const;

/** A path of one server: only `read` makes one, from text that names no other place. */
export class ServerPath {
  readonly #url: URL;

  private constructor(url: URL) {
    this.#url = url;
  }

  /** The whole address, on the server it was read for. */
  get href(): string {
    return this.#url.href;
  }

  /** The path as a browser understood it, which `read` takes again. */
  get path(): string {
    return `${this.#url.pathname}${this.#url.search}${this.#url.hash}`;
  }

  /**
   * `/w/family/p/abc` is a path. `//example.org`, `/\example.org`, `https://example.org` and anything a
   * browser would read as one of them are addresses, and refused: the test is what the path resolves to.
   */
  static read(raw: unknown, origin: string): ServerPath | null {
    if (typeof raw !== "string" || raw.length > LIMITS.address || !raw.startsWith("/")) return null;
    if (!URL.canParse(raw, origin)) return null;
    const resolved = new URL(raw, origin);
    // `/.//example.org` is a path of this server whose own text names another one.
    if (resolved.origin !== origin || resolved.pathname.startsWith("//")) return null;
    const at = new ServerPath(resolved);
    // Encoding makes a path longer, and what is sent on is read again by this same rule.
    return at.path.length <= LIMITS.address ? at : null;
  }
}

/** A notification that passed every check. */
export interface Notice {
  readonly title: string;
  readonly body: string;
  readonly tag: string;
  readonly at: ServerPath;
}

function text(raw: unknown, longest: number): string | null {
  return typeof raw === "string" && raw.length <= longest ? raw : null;
}

/** What `notify` was given, or `null` if any part of it is not what it has to be. */
export function readNotice(raw: unknown, origin: string): Notice | null {
  if (typeof raw !== "object" || raw === null) return null;
  if (!("title" in raw && "body" in raw && "tag" in raw && "path" in raw)) return null;
  const title = text(raw.title, LIMITS.title);
  const body = text(raw.body, LIMITS.body);
  const tag = text(raw.tag, LIMITS.tag);
  const at = ServerPath.read(raw.path, origin);
  if (title === null || body === null || tag === null || at === null) return null;
  if (title.trim() === "" || tag === "") return null;
  return { title, body, tag, at };
}

/** A count for the icon: a whole number from 0 to the limit. */
export function readUnread(raw: unknown): number | null {
  return typeof raw === "number" && Number.isInteger(raw) && raw >= 0 && raw <= LIMITS.unread
    ? raw
    : null;
}

/** What `openExternal` was given, as a link that may be opened outside. */
export function readLink(raw: unknown): ExternalLink | null {
  return typeof raw === "string" ? ExternalLink.read(raw) : null;
}
