import { useEffect, useState } from "react";

/** How long the server may take to say what it offers before the password form shows anyway. */
export const patience = 3000;

/** True once `waiting` has lasted longer than `patience`, for as long as it goes on. */
export function useSlow(waiting: boolean): boolean {
  const [slow, setSlow] = useState(false);
  useEffect(() => {
    if (!waiting) return;
    const timer = window.setTimeout(() => setSlow(true), patience);
    return () => {
      window.clearTimeout(timer);
      setSlow(false);
    };
  }, [waiting]);
  return waiting && slow;
}

/**
 * Whether something is on the screen that the page may put there, and only a person takes away.
 * It shows when `wanted` becomes true, and stays when `wanted` is over: what somebody may have
 * begun to type into does not go by itself. `mounted` says that it was shown at least once, so
 * that it can be kept, hidden, with what was typed.
 */
export function useReveal(wanted: boolean) {
  const [state, setState] = useState({ wanted, shown: wanted, mounted: wanted });
  if (wanted !== state.wanted) {
    setState({ wanted, shown: state.shown || wanted, mounted: state.mounted || wanted });
  }
  return {
    shown: state.shown,
    mounted: state.mounted,
    toggle: () => setState((now) => ({ ...now, shown: !now.shown, mounted: true })),
  };
}

/** Whether `now` is true, or has been at any time since the page was drawn. */
export function useEver(now: boolean): boolean {
  const [ever, setEver] = useState(now);
  if (now && !ever) setEver(true);
  return ever || now;
}
