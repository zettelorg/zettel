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

/** Somebody signed in: the note has done its work. */
export function clearSignedOut(): void {
  writeStored(mark, null);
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
