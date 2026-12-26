/**
 * Loads `path` as a new document in place of this one. Nothing in memory survives, which makes it
 * the way out for whoever must not leave anything behind. Links inside the app use the router.
 */
export function leaveFor(path: string): void {
  window.location.replace(path);
}
