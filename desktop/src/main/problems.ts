/** The words for a page that could not be shown. */

/** Chromium's number for a load that the app itself stopped, which is no failure. */
export const STOPPED = -3;

/** Chromium numbers the errors of certificates from -200 to -299. */
function ofCertificate(code: number): boolean {
  return code <= -200 && code > -300;
}

/** Why the screen that chooses a server is shown instead of the page of `origin`. */
export function problemOf(code: number, said: string, origin: string): string {
  if (ofCertificate(code)) {
    return `The certificate of ${origin} is not one that this computer trusts (${said}). The app does not go on from there: whoever answers may not be your server.`;
  }
  return `${origin} could not be loaded (${said}).`;
}

/**
 * Whose page it was that did not load. During a sign-in the window is at a provider, and words about the
 * person's own server would send them to mend the wrong machine.
 */
export function failedAt(address: string, server: string): string {
  if (!URL.canParse(address)) return server;
  const { origin } = new URL(address);
  return origin === "null" ? server : origin;
}

/** A server whose first page sends the window on to another place, so that there is nothing to show. */
export function sendsOn(origin: string): string {
  return `${origin} sends the app on to another place before it shows anything. The app shows the server that you chose and nothing else: a sign-in that stands in front of a server has to be at the server's own address.`;
}

export function stoppedWorking(origin: string): string {
  return `The page of ${origin} stopped working.`;
}
