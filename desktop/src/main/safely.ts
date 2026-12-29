/**
 * An error in a handler of the main process would otherwise be Electron's to show: a dialog that waits for
 * somebody, with the app standing still behind it. Every handler that a page can reach runs through here
 * instead, where its error is written down and the handler has done nothing.
 */

/**
 * What an error is called. Electron puts the address into the words of a load that failed, and gives such
 * an error a short name as well (`ERR_CONNECTION_REFUSED`): that name is taken, and not the words.
 */
export function nameOf(error: unknown): string {
  if (!(error instanceof Error)) return String(error);
  const code: unknown = "code" in error ? error.code : undefined;
  return typeof code === "string" && code !== "" ? code : error.message;
}

/** Writes down what went wrong. Never the address or the text a page sent: only what our own code says. */
export function complain(what: string, error: unknown): void {
  console.error(`zettel-desktop: ${what}: ${nameOf(error)}`);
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
