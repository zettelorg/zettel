import { useCallback, useEffect, useRef } from "react";

/**
 * Whether the component is still on the page, for what happens after a slow answer: somebody who
 * has gone elsewhere meanwhile is not taken along. What the answer means is done all the same.
 */
export function useShown(): () => boolean {
  const shown = useRef(false);
  useEffect(() => {
    shown.current = true;
    return () => {
      shown.current = false;
    };
  }, []);
  return useCallback(() => shown.current, []);
}
