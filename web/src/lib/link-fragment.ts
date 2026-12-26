import { redirect } from "@tanstack/react-router";
import { useSyncExternalStore } from "react";

/**
 * The pages that are reached by a link with a secret after its `#`: the fragment is never sent to
 * a server and stays out of its logs.
 */
export const linkPaths = ["/setup", "/reset", "/invite"] as const;
export type LinkPath = (typeof linkPaths)[number];

/** What a link carried, and which link of this document's life it was. */
export interface HeldFragment {
  text: string;
  /** Tells two links apart where the text itself must not appear, as in a query key. */
  serial: number;
}

const held = new Map<LinkPath, HeldFragment>();
const listeners = new Set<() => void>();
let taken = 0;

function changed(): void {
  for (const notify of listeners) notify();
}

function subscribe(notify: () => void): () => void {
  listeners.add(notify);
  return () => {
    listeners.delete(notify);
  };
}

const linkPath = (path: string) => linkPaths.find((one) => one === path);

/**
 * Call it first for every address the app is about to show. A fragment on one of the link pages
 * is taken into memory, and the address is replaced by one without it, so that the secret is in
 * no history entry, no bookmark and no screenshot. It does not wait for the page's code, nor for
 * the server: the fragment is gone even when nothing else can be shown.
 */
export function takeLinkFragment(location: { pathname: string; searchStr: string; hash: string }) {
  const path = linkPath(location.pathname);
  if (path === undefined || location.hash === "") return;
  // The same link opened again is the same link.
  if (held.get(path)?.text !== location.hash) {
    taken += 1;
    held.set(path, { text: location.hash, serial: taken });
    changed();
  }
  throw redirect({ href: location.pathname + location.searchStr, replace: true });
}

/** What the link to this page carried, kept for as long as the document lives, or `null`. */
export function useLinkFragment(path: LinkPath): HeldFragment | null {
  return useSyncExternalStore(subscribe, () => heldLinkFragment(path));
}

/** The same for code that runs before any page is drawn. */
export function heldLinkFragment(path: LinkPath): HeldFragment | null {
  return held.get(path) ?? null;
}

/** Drops what a link carried, once it is used up. */
export function forgetLinkFragment(path: LinkPath): void {
  if (held.delete(path)) changed();
}
