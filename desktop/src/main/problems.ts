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

export function stoppedWorking(origin: string): string {
  return `The page of ${origin} stopped working.`;
}
