import { useCallback, useSyncExternalStore } from "react";

/**
 * The width below which the sidebar is a drawer: the exact complement of the `shell` breakpoint
 * in theme.css, in the same unit.
 */
export const NARROW_QUERY = "(width < 760px)";

/** Whether a media query matches, kept current as the window changes. */
export function useMediaQuery(query: string): boolean {
  const subscribe = useCallback(
    (notify: () => void) => {
      const list = window.matchMedia(query);
      list.addEventListener("change", notify);
      return () => {
        list.removeEventListener("change", notify);
      };
    },
    [query],
  );
  return useSyncExternalStore(subscribe, () => window.matchMedia(query).matches);
}
