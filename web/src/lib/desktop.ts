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
 * Whether a link can ask for a tab of its own. A browser has tabs. The desktop app has one window
 * for a server and gives no other: a new window does nothing there, whoever asks for it. This is
 * the one place that decides it, and `windows.ts` is what opens a tab, or what there is in its place.
 */
export function hasTabs(): boolean {
  return desktopApp() === null;
}
