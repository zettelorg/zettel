/**
 * What a page does about tabs and windows. A tab of its own for an address, and what there is in
 * its place where there are no tabs (`hasTabs`): nothing else in the app opens a tab or a window.
 * And the end of a screen that the desktop app has a window for. It is apart from `desktop.ts`,
 * which says whether the app is there, so that the first page does not load what it never does.
 */
import { desktopApp, hasTabs } from "./desktop";

/**
 * Opens an address in a tab of its own, which knows nothing of this one. Where there are no tabs,
 * `here` says what happens in its place.
 */
export function openTab(href: string, here: () => void): void {
  if (hasTabs()) window.open(href, "_blank", "noopener,noreferrer");
  else here();
}

/**
 * Opens what a link leads to, whatever address that is, in a tab of its own. Where there are no
 * tabs, in the desktop app, a page of this server takes the place of this one, and an address of
 * another place goes to the browser of the system: the app opens one for a press on the page, and
 * a new window for none.
 */
export function openLink(href: string): void {
  openTab(href, () => {
    const to = new URL(href, window.location.href);
    if (to.origin === window.location.origin) window.open(to.href, "_self");
    else desktopApp()?.openExternal(to.href);
  });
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
