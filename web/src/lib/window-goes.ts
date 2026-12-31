/**
 * Runs `act` in each moment that may be the last one of this window, until `signal` ends it: when it
 * is closed, reloaded or left, and when it is hidden, since one that is hidden may never be shown
 * again.
 */
export function whenWindowGoes(act: () => void, signal: AbortSignal): void {
  window.addEventListener("pagehide", act, { signal });
  document.addEventListener(
    "visibilitychange",
    () => {
      if (document.visibilityState === "hidden") act();
    },
    { signal },
  );
}
