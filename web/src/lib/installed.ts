/**
 * Matches in a window of its own, without the bars of a browser around the page: Zettel opened from
 * its icon, after somebody installed it or added it to their home screen.
 */
export const INSTALLED_QUERY = "(display-mode: standalone)";

/** Whether this is that window now. */
export function isInstalled(): boolean {
  return window.matchMedia(INSTALLED_QUERY).matches;
}
