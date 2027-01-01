import { useEffect, useRef, type FocusEvent, type RefObject } from "react";
import { focusStill } from "@/lib/focus";

/**
 * Keeps the keyboard in a box. A browser gives it to nobody when what has it is taken off the screen, as a card is that goes to
 * another column. `find` says where the keyboard goes then: `was` is what is gone. Whoever goes elsewhere is left alone, and
 * `onLeft` says from where to where.
 */
export function useKeptFocus(
  box: RefObject<HTMLElement | null>,
  find: (was: HTMLElement, box: HTMLElement) => HTMLElement | null | undefined,
  onLeft?: (from: HTMLElement, to: Element | null) => void,
) {
  const had = useRef<HTMLElement | null>(null);
  useEffect(() => {
    // A list beside its cell is taken away while the browser still moves the keyboard to what was pressed, and before React tells
    // of it. Who hears of that first knows that it goes elsewhere.
    const leaves = ({ target, relatedTarget }: globalThis.FocusEvent) => {
      if (relatedTarget !== null && target === had.current) had.current = null;
    };
    document.addEventListener("focusout", leaves, true);
    return () => document.removeEventListener("focusout", leaves, true);
  }, []);
  useEffect(() => {
    const was = had.current;
    if (was === null || box.current === null || was.isConnected) return;
    if (document.activeElement !== document.body) return;
    focusStill(find(was, box.current));
  });
  return {
    onFocus: ({ target }: FocusEvent<HTMLElement>) => {
      had.current = target;
    },
    // React says nothing of what it takes away itself.
    onBlur: ({ target, relatedTarget }: FocusEvent<HTMLElement>) => {
      // Another window has it for a while, and gives it back.
      if (document.activeElement === target) return;
      had.current = null;
      onLeft?.(target, relatedTarget);
    },
  };
}
