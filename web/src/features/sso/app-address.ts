/** `http://127.0.0.1:49152/…`: this computer by its number, and a port that a program can take for itself. */
const onThisComputer = /^http:\/\/127\.0\.0\.1:\d{4,5}\/\?/;

/**
 * Where the desktop app waits for the browser, on the computer of the person. Only `read` makes
 * one, from what our own server wrote. It is this computer and nothing else, by its number: a name
 * such as `localhost` can be made to lead elsewhere.
 */
export class AppAddress {
  /** Private, so that an object that merely has an `href` is not an `AppAddress`. */
  readonly #href: string;

  private constructor(href: string) {
    this.#href = href;
  }

  get href(): string {
    return this.#href;
  }

  static read(raw: string): AppAddress | null {
    return onThisComputer.test(raw) && URL.canParse(raw) ? new AppAddress(raw) : null;
  }
}
