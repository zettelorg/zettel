/** A path in this app that is safe to go to. Only `safeNext` makes one. */
export class LocalPath {
  /** Private, so that an object that merely has an `href` is not a `LocalPath`. */
  readonly #href: string;

  private constructor(href: string) {
    this.#href = href;
  }

  get href(): string {
    return this.#href;
  }

  static read(raw: unknown): LocalPath | null {
    if (typeof raw !== "string" || !raw.startsWith("/")) return null;
    const { origin } = window.location;
    if (!URL.canParse(raw, origin)) return null;
    // Read as the browser will: it takes "/\" and "/<tab>/" for "//", the start of another host.
    const url = new URL(raw, origin);
    if (url.origin !== origin) return null;
    // "/.//host" is on this server, but what is left of it once read starts with "//" again.
    const href = url.pathname + url.search + url.hash;
    const isLogin = /^\/login\/*$/i.test(url.pathname);
    return href.startsWith("//") || isLogin ? null : new LocalPath(href);
  }
}

/**
 * The page to go on to after signing in, from the address bar, so anyone could have written it.
 * `null` unless it is a path in this app other than the login page itself.
 */
export const safeNext = (raw: unknown): LocalPath | null => LocalPath.read(raw);
