import { request } from "@/api/request";
import { askBefore, closeAllBodies, KeptOpen } from "@/editor";
import { reload } from "@/lib/leave";

import { askTabs } from "./tabs";

/** `false` when the person, asked about what is not saved, did not go on. */
async function wentOn(asked: Promise<void>): Promise<boolean> {
  try {
    await asked;
    return true;
  } catch (error) {
    if (error instanceof KeptOpen) return false;
    throw error;
  }
}

/**
 * Closes the pages that are open, once nothing is unsaved on them or in another tab of this browser:
 * after the sign-out all of that is gone from the browser, in every tab. `false` when the person,
 * shown what is not saved, chose to stay: then nothing has happened, and nothing is to be said.
 */
export const pagesClosed = (): Promise<boolean> => wentOn(closeAllBodies(askTabs));

/**
 * Whether the person goes on to delete their account: nothing is unsaved in any tab, or they drop it.
 * Ask before the server is told, because nothing can be saved afterwards. The pages stay open: the
 * server may refuse.
 */
export const mayDeleteAccount = (): Promise<boolean> =>
  wentOn(askBefore("delete_account", askTabs));

/**
 * Whether somebody else may sign in at this browser: no other tab has anything unsaved of whoever was
 * there before, or the person, told of it, goes on. The other tabs drop it when they hear who is
 * signed in now.
 */
export async function othersLetGo(): Promise<boolean> {
  takingOver = true;
  try {
    const went = await wentOn(askBefore("sign_in", askTabs));
    // Not going on ends in a page that is loaded anew. Until then nothing else takes what is here.
    takingOver = !went;
    return went;
  } catch (error) {
    takingOver = false;
    throw error;
  }
}

let takingOver = false;

/**
 * Whether somebody is being asked here about what the person before them left unsaved. Their answer
 * decides what becomes of this page: news that the browser is somebody else's waits for it.
 */
export const isTakingOver = (): boolean => takingOver;

/**
 * The person did not go on when asked: the session they have just got is ended again, and the page
 * is loaded anew, as it was before they signed in. It never answers: the page is about to go.
 */
export async function undoSignIn(): Promise<never> {
  await request("POST /api/auth/logout", {}).catch(() => undefined);
  reload();
  // The browser may have asked whether to leave, and the person stayed. Then the page is as it was
  // before anybody signed in, and it hears again who the browser belongs to.
  setTimeout(() => {
    takingOver = false;
  }, STAYED_AFTER_MS);
  return new Promise<never>(() => undefined);
}

/** A page that is still here so long after it was to be loaded anew has stayed. */
export const STAYED_AFTER_MS = 1000;
