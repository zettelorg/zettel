import { useCallback } from "react";

/**
 * A row that is read leaves the list of what is unread, and the button that marked it goes with
 * it, as "All as read" does once it is done: whoever pressed it with a key would be nowhere. The
 * focus goes on to the row that stands there then, or, without one, to the first button of the
 * screen. The result is the `ref` of what holds them all.
 */
export function useFocusKept() {
  return useCallback((place: HTMLElement | null) => {
    if (place === null) return undefined;
    /** Which row had the focus last, or -1 for a button above them; `null` while the focus is elsewhere. */
    let row: number | null = null;
    const rows = () => [...place.querySelectorAll("li")];
    const entered = ({ target }: FocusEvent) => {
      row = rows().findIndex((one) => target instanceof Node && one.contains(target));
    };
    const left = ({ relatedTarget }: FocusEvent) => {
      if (relatedTarget !== null) row = null;
    };
    const goOn = () => {
      const isLost = document.activeElement === null || document.activeElement === document.body;
      if (row === null || !isLost) return;
      const next = rows()[Math.max(row, 0)] ?? rows().at(-1);
      (next ?? place).querySelector<HTMLElement>("a, button")?.focus();
    };
    place.addEventListener("focusin", entered);
    place.addEventListener("focusout", left);
    const watch = new MutationObserver(goOn);
    watch.observe(place, { childList: true, subtree: true });
    return () => {
      watch.disconnect();
      place.removeEventListener("focusin", entered);
      place.removeEventListener("focusout", left);
    };
  }, []);
}
