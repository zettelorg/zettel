import type { LocalPath } from "./local-path";

/** Where a page may be left for: a checked path, or one of the few this app writes itself. */
export type Destination = LocalPath | "/" | "/login?signed_out" | `/login?next=${string}`;

/**
 * Loads another page of the app as a new document in place of this one. Nothing in memory
 * survives, which makes it the way out for whoever must not leave anything behind. Links inside
 * the app use the router.
 */
export function leaveFor(to: Destination): void {
  window.location.replace(typeof to === "string" ? to : to.href);
}

/** Loads this page anew, for the same reason. */
export function reload(): void {
  window.location.reload();
}
