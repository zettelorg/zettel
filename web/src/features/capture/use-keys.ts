import { useEffect, useEffectEvent, type RefObject } from "react";

export interface Keys {
  /** Ctrl or Cmd with Enter. */
  send: () => void;
  /** Escape. */
  leave: () => void;
}

/**
 * The keys of the screen, from anywhere in it, and from a window in which nothing has the focus.
 * A key that is pressed in something drawn above the screen, as a list of choices or a dialog is,
 * belongs to that: Escape closes it, and nobody leaves.
 */
export function useKeys(screen: RefObject<HTMLElement | null>, keys: Keys): void {
  const press = useEffectEvent((event: KeyboardEvent) => {
    if (event.defaultPrevented || event.isComposing) return;
    const { target } = event;
    const inScreen = target instanceof Node && screen.current?.contains(target) === true;
    if (!inScreen && target !== document.body) return;
    // On a link the same keys are the browser's: they open it in a new tab.
    const onLink = target instanceof Element && target.closest("a[href]") !== null;
    if (event.key === "Escape") {
      event.preventDefault();
      keys.leave();
    } else if (event.key === "Enter" && (event.ctrlKey || event.metaKey) && !onLink) {
      // Also keeps a field of one line from sending the form a second time.
      event.preventDefault();
      keys.send();
    }
  });
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      press(event);
    };
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
    };
  }, []);
}
