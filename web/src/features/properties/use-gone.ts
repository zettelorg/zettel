import { useEffect, useEffectEvent, useRef, type RefObject } from "react";

/**
 * Says when something is gone from the screen, whoever took it away, and tells whether it is still there. Something that React
 * takes out and puts back at once is not gone.
 */
export function useGone(onGone: () => void): RefObject<boolean> {
  const isHere = useRef(false);
  const gone = useEffectEvent(onGone);
  useEffect(() => {
    isHere.current = true;
    return () => {
      isHere.current = false;
      queueMicrotask(() => {
        if (!isHere.current) gone();
      });
    };
  }, []);
  return isHere;
}
