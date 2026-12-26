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
  writeStored(owed, null);
}

const owed = "sign-out-owed";

/**
 * Notes that the person signed out here and the server has not confirmed it: it may still hold
 * the session, and the browser its cookie. Until the server was told, this browser asks it nothing
 * else in that person's name. Call it after `eraseLocalData()`, like the note above.
 */
export function markSignOutOwed(): void {
  writeStored(owed, "yes");
}

/** The server has ended the session, or says that there is none. */
export function clearSignOutOwed(): void {
  writeStored(owed, null);
}

/** Whether a sign-out here still has to reach the server. */
export function signOutOwed(): boolean {
  return readStored(owed) !== null;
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
