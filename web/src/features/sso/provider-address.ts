/** This machine itself, where plain HTTP crosses no network: development and the browser tests. */
const loopback = /^(?:localhost|127(?:\.\d{1,3}){3}|\[::1\])$/;

/**
 * An address at a provider that a browser may be sent to. Only `read` makes one, from what our own
 * server names: `https:`, or `http:` on this machine. Everything else is refused, `javascript:`
 * above all, which would run as this page.
 */
export class ProviderAddress {
  /** Private, so that an object that merely has an `href` is not a `ProviderAddress`. */
  readonly #href: string;

  private constructor(href: string) {
    this.#href = href;
  }

  get href(): string {
    return this.#href;
  }

  static read(raw: string): ProviderAddress | null {
    // Without a base: a path or a bare host name is no address of a provider.
    if (!URL.canParse(raw)) return null;
    const { protocol, hostname, href } = new URL(raw);
    const safe = protocol === "https:" || (protocol === "http:" && loopback.test(hostname));
    return safe ? new ProviderAddress(href) : null;
  }
}
