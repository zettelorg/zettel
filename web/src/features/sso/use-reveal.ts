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
 * Whether `now` is true, or has been at any time since the page was drawn. For a form that the page
 * puts on the screen: what somebody may have begun to type into does not go by itself.
 */
export function useEver(now: boolean): boolean {
  const [ever, setEver] = useState(now);
  if (now && !ever) setEver(true);
  return ever || now;
}
