import { closeAllBodies, KeptOpen } from "@/editor";

import { askTabs } from "./tabs";

/**
 * Closes the pages that are open, once nothing is unsaved on them or in another tab of this browser:
 * after the sign-out all of that is gone from the browser, in every tab. `false` when the person,
 * shown what is not saved, chose to stay: then nothing has happened, and nothing is to be said.
 */
export async function pagesClosed(): Promise<boolean> {
  try {
    await closeAllBodies(askTabs);
    return true;
  } catch (error) {
    if (error instanceof KeptOpen) return false;
    throw error;
  }
}
