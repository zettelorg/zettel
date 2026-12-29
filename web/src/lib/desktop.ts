/**
 * What the desktop app gives the page that it shows. It is there only in the top frame of the
 * server that somebody chose in the app, and nowhere in a browser.
 */
export interface ZettelDesktop {
  /** The version of the desktop app. */
  readonly version: string;
  /** Shows a notification. `path` is a path of this server, which a press on it opens. */
  notify(notification: { title: string; body: string; tag: string; path: string }): void;
  /** The number on the icon of the app. 0 takes it away. */
  setUnread(count: number): void;
  /** Opens an `http`, `https` or `mailto` address in the browser of the system. */
  openExternal(url: string): void;
}

declare global {
  interface Window {
    readonly zettelDesktop?: ZettelDesktop;
  }
}

/**
 * The desktop app around this page, or `null` in a browser. This module is the only one that
 * names what the app puts into the window: eslint refuses the name everywhere else.
 */
export function desktopApp(): ZettelDesktop | null {
  return window.zettelDesktop ?? null;
}

/**
 * For a screen that is done, as the quick note is once it is saved: closes the window of the
 * desktop app that shows it, and says whether there was one. In a browser the tab is the
 * person's: nothing is tried there, and the screen goes on by itself.
 *
 * The page only says that it is done. What that means for a window, to go or to be kept for the
 * next time, is the desktop app's to decide.
 */
export function closeDesktopWindow(): boolean {
  if (desktopApp() === null) return false;
  window.close();
  return true;
}
