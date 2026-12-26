import { useEffect, useSyncExternalStore } from "react";

import { listenForSwitcherKey, quickOpen, type Opening } from "@/lib/quick-open";

/** Opens the switcher, from a button anywhere. */
export const openSwitcher = quickOpen.open;
export const closeSwitcher = quickOpen.close;
/** What was typed between the key and the box, for the box to begin with. */
export const takeTypedEarly = quickOpen.takeTyped;

/** Whether the switcher is asked for, and since when. */
export function useSwitcherOpening(): Opening {
  return useSyncExternalStore(quickOpen.subscribe, quickOpen.get);
}

const always = () => true;

/**
 * Opens the switcher on Ctrl or Cmd + K, from anywhere in the window, for as long as the caller is
 * mounted. The app listens from its first code already; this is for a screen outside it.
 */
export function useSwitcherHotkey(): void {
  useEffect(() => listenForSwitcherKey(always), []);
}

/** How many switchers are drawn. A request stands only while one can show it, or is on its way. */
let drawn = 0;

/**
 * For the switcher itself: when the last one goes, as on leaving the workspace, what was asked of
 * it goes with it, and does not come back on the next screen. A request that came before any
 * switcher was drawn stays, for the one that is about to be.
 */
export function useSwitcherDrawn(): void {
  useEffect(() => {
    drawn += 1;
    return () => {
      drawn -= 1;
      // Not at once: in development React takes every component away once and puts it back.
      queueMicrotask(() => {
        if (drawn === 0) quickOpen.close();
      });
    };
  }, []);
}
