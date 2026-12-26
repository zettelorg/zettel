import { askBeforeTakingOver, closeAllBodies, KeptOpen } from "@/editor";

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
 * Whether somebody else may sign in at this browser: no other tab has anything unsaved of whoever was
 * there before, or the person, told of it, goes on. The other tabs drop it when they hear who is
 * signed in now.
 */
export const othersLetGo = (): Promise<boolean> => wentOn(askBeforeTakingOver(askTabs));
