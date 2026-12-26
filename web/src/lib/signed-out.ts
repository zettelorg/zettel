import { useSyncExternalStore } from "react";

import { readStored, writeStored } from "./storage";

const mark = "signed-out";

/**
 * Here, and not with the single sign-on screens that read it, because signing out is part of the
 * first code a page loads, and those screens are not.
 *
 * Notes for every tab of this browser that its person signed out, so that none of them goes to the
 * provider by itself and signs them straight back in. Call it after `eraseLocalData()`, which would
 * erase the note. It lasts until somebody signs in: the browser becomes theirs then, and what was
 * stored for nobody is erased with the rest.
 */
export function markSignedOut(): void {
  writeStored(mark, "yes");
}

/** Somebody signed in: the notes have done their work. */
export function clearSignedOut(): void {
  writeStored(mark, null);
  forgetOwed();
}

/**
 * The name of the note that a sign-out is owed to the server. It holds nothing of the person's, and
 * erasing their data leaves it: every tab does that at a sign-out, and one that is slow would take
 * the note of the tab that was asked. The server would keep the session, and the login page would
 * find the person signed in.
 */
export const owedNote = "sign-out-owed";

/** Whoever shows how far a sign-out has got, and whether this page is telling the server now. */
const watchers = new Set<() => void>();
let telling = false;

/** The browser kept no note, as when its storage is full or blocked: only this page knows then. */
let isOwedHere = false;

function forgetOwed(): void {
  isOwedHere = false;
  writeStored(owedNote, null);
}

function changed(): void {
  for (const watcher of watchers) watcher();
}

/**
 * Notes that the person signed out here and the server has not confirmed it: it may still hold
 * the session, and the browser its cookie. Until the server was told, this browser asks it nothing
 * else in that person's name.
 *
 * Whether the next page and the other tabs can read the note is the answer.
 */
export function markSignOutOwed(): boolean {
  writeStored(owedNote, "yes");
  isOwedHere = readStored(owedNote) === null;
  changed();
  return !isOwedHere;
}

/** The server has ended the session, or says that there is none. */
export function clearSignOutOwed(): void {
  forgetOwed();
  changed();
}

/** This page is telling the server of the sign-out, or has stopped. */
export function tellingOfSignOut(now: boolean): void {
  telling = now;
  changed();
}

/**
 * What a page says about a sign-out here: nothing once the server knows (`settled`) and while it
 * is being told (`telling`), and that it could not be told when the try has failed (`untold`).
 */
export type SignOutStanding = "settled" | "telling" | "untold";

export function useSignOutStanding(): SignOutStanding {
  return useSyncExternalStore(
    (watcher) => {
      watchers.add(watcher);
      // Another tab may be the one that reaches the server.
      window.addEventListener("storage", watcher);
      return () => {
        watchers.delete(watcher);
        window.removeEventListener("storage", watcher);
      };
    },
    () => (!signOutOwed() ? "settled" : telling ? "telling" : "untold"),
  );
}

/** Whether a sign-out here still has to reach the server. */
export function signOutOwed(): boolean {
  return isOwedHere || readStored(owedNote) !== null;
}

/** Whether somebody signed out in this browser and nobody has signed in since. */
export function signedOutHere(): boolean {
  return readStored(mark) !== null;
}

const stay = "sso-stay";

/**
 * Notes for this tab alone that its person said "Stay here" when the sign-in page was about to go
 * to a provider by itself. Back from the provider would otherwise leave for it once more. Like the
 * note above it ends when somebody signs in, the same person included.
 */
export function rememberStay(): void {
  writeStored(stay, "yes", "sessionStorage");
}

export function clearStay(): void {
  writeStored(stay, null, "sessionStorage");
}

export function choseToStay(): boolean {
  return readStored(stay, "sessionStorage") !== null;
}
