/** The longest address that the shell takes from a page, or hands to the system. */
export const LONGEST_ADDRESS = 2048;

/** What the system's browser, or its mail program, may be given. */
const SCHEMES: ReadonlySet<string> = new Set(["http:", "https:", "mailto:"]);

/**
 * An address that may be opened outside the app. Only `read` makes one: `http`, `https` and `mailto`,
 * and no other scheme, so that nothing a page names can start a program or open a file.
 */
export class ExternalLink {
  readonly #href: string;

  private constructor(href: string) {
    this.#href = href;
  }

  get href(): string {
    return this.#href;
  }

  static read(raw: string): ExternalLink | null {
    if (raw.length > LONGEST_ADDRESS || !URL.canParse(raw)) return null;
    const url = new URL(raw);
    if (!SCHEMES.has(url.protocol)) return null;
    // A name and a password in front of the host are how an address pretends to be another one.
    if (url.username !== "" || url.password !== "") return null;
    // Encoding makes an address longer, and this is the text that the system is given.
    return url.href.length <= LONGEST_ADDRESS ? new ExternalLink(url.href) : null;
  }
}
