import { clear } from "idb-keyval";

import type { Me } from "@/api/types";
import { runErasers } from "@/lib/erasers";
import { eraseStored, readStored, writeStored } from "@/lib/storage";

import { queryClient } from "./query-client";

/** Whose data is on this browser's disk. */
const owner = "person";

/** The account whose data is on this browser's disk, or `null` while it is nobody's. */
export function diskOwner(): string | null {
  return readStored(owner);
}

/**
 * How a page and its browser stand to each other. A page is drawn for one person (`mine`, `null`
 * on the login page), and the browser can meanwhile belong to another (`now`), in another tab or
 * after a visit to a provider. Every rule about a change of person starts from one of these.
 */
export type Standing = "nobody" | "arrived" | "same" | "gone" | "replaced";

export function comparePerson(mine: string | null, now: string | null): Standing {
  if (mine === null) return now === null ? "nobody" : "arrived";
  if (now === null) return "gone";
  return mine === now ? "same" : "replaced";
}

/** What opening a database fails with where the browser offers none, as in some private windows. */
const unavailable = ["InvalidStateError", "SecurityError"];

/**
 * Whether there is a database that could hold anything. Asked by opening another one, because the
 * same errors on the real one can also mean that it was not emptied.
 */
async function hasDatabase(): Promise<boolean> {
  if (!("indexedDB" in globalThis)) return false;
  try {
    const probe = indexedDB.open("zettel-probe");
    await new Promise<void>((resolve, reject) => {
      probe.addEventListener("success", () => resolve());
      probe.addEventListener("error", () => reject(probe.error ?? new Error("no reason given")));
    });
    probe.result.close();
    indexedDB.deleteDatabase("zettel-probe");
    return true;
  } catch (error) {
    if (error instanceof DOMException && unavailable.includes(error.name)) return false;
    throw error;
  }
}

/** The owner's name goes last: if the database fails, the next page still sees whose it is. */
async function eraseDisk(): Promise<void> {
  if (await hasDatabase()) await clear();
  eraseStored();
}

/** Erases what is on disk for someone who is still signed in. */
export async function eraseSavedData(): Promise<void> {
  const person = diskOwner();
  await eraseDisk();
  writeStored(owner, person);
}

/** Erases the person's data from this page, and not from the disk. */
export async function eraseMemory(): Promise<void> {
  queryClient.clear();
  await runErasers();
}

/** Erases every copy of the person's data in this browser, in memory and on disk. */
export async function eraseLocalData(): Promise<void> {
  try {
    await eraseMemory();
  } finally {
    await eraseDisk();
  }
}

/**
 * Makes the disk this person's. What someone else left there is erased first, so nothing may read
 * it before this is done. It covers every way to sign in, also one that never ran code here.
 * Also what is there while the disk is nobody's: a tab that was slow to go can have written it after
 * the last person's data was erased.
 */
export async function claimBrowser({ user_id }: Me): Promise<void> {
  if (diskOwner() !== user_id) await eraseDisk();
  writeStored(owner, user_id);
  writeStored(signedOut, null, "sessionStorage");
}

const signedOut = "signed-out";

/** Notes in this tab that its person signed out, until someone signs in. */
export function rememberSignOut(): void {
  writeStored(signedOut, "yes", "sessionStorage");
}

export function wasSignedOut(): boolean {
  return readStored(signedOut, "sessionStorage") !== null;
}
