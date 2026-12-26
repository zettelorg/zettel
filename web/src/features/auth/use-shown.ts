import { useRouter } from "@tanstack/react-router";
import { useCallback, useEffect, useRef } from "react";

/**
 * Whether the person is still where the component was shown, for what happens after a slow answer:
 * somebody who has gone elsewhere meanwhile is not taken along. What the answer means is done all
 * the same. They have gone as soon as the address says so: this component stays on the page until
 * the next one has loaded.
 */
export function useShown(): () => boolean {
  const router = useRouter();
  /** The address while the component is on the page. */
  const shownAt = useRef<string | null>(null);
  useEffect(() => {
    shownAt.current = router.state.location.pathname;
    return () => {
      shownAt.current = null;
    };
  }, [router]);
  return useCallback(() => shownAt.current === router.state.location.pathname, [router]);
}
