import { readStored, writeStored } from "@/lib/storage";

const mark = "signed-out";

/**
 * Notes for every tab of this browser that its person signed out, so that none of them goes to the
 * provider by itself and signs them straight back in. Call it after `eraseLocalData()`, which would
 * erase the note. It lasts until somebody signs in: the browser becomes theirs then, and what was
 * stored for nobody is erased with the rest.
 */
export function markSignedOut(): void {
  writeStored(mark, "yes");
}

/** Whether somebody signed out in this browser and nobody has signed in since. */
export function signedOutHere(): boolean {
  return readStored(mark) !== null;
}
