import { writeStored } from "@/lib/storage";

/**
 * Notes for every tab of this browser that its person signed out, so that none of them goes to the
 * provider by itself and signs them straight back in. Call it after `eraseLocalData()`, which would
 * erase the note.
 */
export function markSignedOut(): void {
  writeStored("signed-out", "yes");
}
