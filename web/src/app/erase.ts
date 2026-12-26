import { clear } from "idb-keyval";

import { eraseStored } from "@/lib/storage";

import { queryClient } from "./query-client";

/** Erases what this browser keeps on disk about the person: IndexedDB and local storage. */
export async function eraseSavedData(): Promise<void> {
  eraseStored();
  try {
    await clear();
  } catch {
    // No IndexedDB, as in some private windows. Then nothing was saved there either.
  }
}

/** Erases every copy of the person's data in this browser, in memory and on disk. */
export async function eraseLocalData(): Promise<void> {
  queryClient.clear();
  await eraseSavedData();
}
