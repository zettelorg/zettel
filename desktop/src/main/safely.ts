/**
 * An error in a handler of the main process would otherwise be Electron's to show: a dialog that waits for
 * somebody, with the app standing still behind it. Every handler that a page can reach runs through here
 * instead, where its error is written down and the handler has done nothing.
 */

/** Writes down what went wrong. Never the address or the text a page sent: only what our own code says. */
export function complain(what: string, error: unknown): void {
  const said = error instanceof Error ? error.message : String(error);
  console.error(`zettel-desktop: ${what}: ${said}`);
}

/** The same function, which does nothing but complain when it throws. */
export function safely<Given extends unknown[]>(
  what: string,
  run: (...given: Given) => void,
): (...given: Given) => void {
  return (...given) => {
    try {
      run(...given);
    } catch (error) {
      complain(what, error);
    }
  };
}
