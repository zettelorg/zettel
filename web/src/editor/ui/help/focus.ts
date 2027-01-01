import { focusStill } from "@/lib/focus";
/** The card around an element. */
const CARD = ".hp-card";

/**
 * Moves the keyboard on inside the card. **Never from where somebody types**: what comes while they write on the
 * page waits for them, and the next key is a key of their text. Where nothing has the keyboard, the button that had it
 * has gone with what was pressed.
 */
export function takeFocus(element: HTMLElement | null): void {
  const at = document.activeElement;
  const isFree = at === null || at === document.body || element?.closest(CARD)?.contains(at);
  if (isFree) focusStill(element);
}
