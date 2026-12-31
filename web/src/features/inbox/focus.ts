import { useCallback } from "react";

/** Marks the button that brings the older rows. */
const OLDER = "[data-older]";

/** Where the focus goes on when what has it is taken away. */
type Next =
  /** Behind a row that is gone: to the one that stands in its place then, or to the last. */
  | { to: "row"; at: number }
  /** Behind "Show older" that has brought the last ones: to the first of those. */
  | { to: "new"; at: number }
  /** Behind a button above the list: to the first of them, which stays. */
  | { to: "top" };

/** What has the focus, and where it goes on from there. */
interface Held {
  element: Element;
  next: Next;
}

const rowsIn = (place: HTMLElement): HTMLElement[] => [...place.querySelectorAll("li")];

/** Where the focus goes on from an element that is on the screen, as the rows are now. */
function nextFrom(place: HTMLElement, element: Element): Next {
  const rows = rowsIn(place);
  if (element.closest(OLDER) !== null) return { to: "new", at: rows.length };
  const at = rows.findIndex((row) => row.contains(element));
  return at >= 0 ? { to: "row", at } : { to: "top" };
}

/** Whether the focus is nobody's: whoever has it by now keeps it. */
const isFree = (): boolean =>
  document.activeElement === null || document.activeElement === document.body;

function goTo(place: HTMLElement, next: Next): void {
  const rows = rowsIn(place);
  const row = next.to === "top" ? undefined : (rows[next.at] ?? rows.at(-1));
  (row ?? place).querySelector<HTMLElement>("a, button")?.focus();
}

/** What is held after the list has changed: the same, as the rows are now, or nothing once it is gone. */
function afterChange(place: HTMLElement, held: Held): Held | null {
  const { element, next } = held;
  if (element.isConnected) return { element, next: nextFrom(place, element) };
  if (isFree()) goTo(place, next);
  return null;
}

/** Whether the person has left the element, and not the element the page: some browsers say the same of both. */
const wasLeft = (element: Element): boolean =>
  element.isConnected && document.activeElement !== element;

/** Follows the focus in `place` until the result is called. */
function follow(place: HTMLElement): () => void {
  const now: { held: Held | null } = { held: null };
  const entered = ({ target }: FocusEvent) => {
    if (target instanceof Element) now.held = { element: target, next: nextFrom(place, target) };
  };
  const left = () => {
    queueMicrotask(() => {
      if (now.held !== null && wasLeft(now.held.element)) now.held = null;
    });
  };
  const watch = new MutationObserver(() => {
    if (now.held === null) return;
    const after = afterChange(place, now.held);
    // Where it has gone on to is held already.
    if (after !== null || !now.held.element.isConnected) now.held = after;
  });
  place.addEventListener("focusin", entered);
  place.addEventListener("focusout", left);
  watch.observe(place, { childList: true, subtree: true });
  return () => {
    watch.disconnect();
    place.removeEventListener("focusin", entered);
    place.removeEventListener("focusout", left);
  };
}

/**
 * A row that is read leaves the list of what is unread, and the button that marked it goes with it;
 * so do "All as read" once it is done and "Show older" once there is nothing older. Whoever pressed
 * one with a key would be nowhere, so the focus goes on. **Only if what had the focus was itself
 * taken away**: whoever pressed on an empty place, or went on to something else, keeps what they
 * have. The result is the `ref` of what holds the list and its buttons.
 */
export const useFocusKept = () =>
  useCallback((place: HTMLElement | null) => (place === null ? undefined : follow(place)), []);
