import { useCallback, useLayoutEffect, useRef, type FocusEvent, type MouseEvent } from "react";
import { focusStill } from "../lib/focus";

/**
 * The focus of a palette: in its box from the step in which that is drawn, so that a key that
 * follows the one that opened it does not fall between, and back where it was when the palette is
 * put away. The dialog would do both, but a step later, and it only knows where the focus was if
 * it took it itself.
 */
export function usePaletteFocus(open: boolean) {
  const box = useRef<HTMLInputElement | null>(null);
  const before = useRef<HTMLElement | null>(null);

  const take = useCallback((element: HTMLInputElement | null) => {
    box.current = element ?? box.current;
    const had = document.activeElement;
    if (element === null || had === element) return;
    const popup = element.closest('[role="dialog"]');
    if (had instanceof HTMLElement && had !== document.body && popup?.contains(had) !== true) {
      before.current = had;
    }
    focusStill(element);
  }, []);

  // Opened again while it was still on its way out: the box is the one of before.
  useLayoutEffect(() => {
    if (open && box.current?.isConnected === true) take(box.current);
  }, [open, take]);

  /**
   * Where the focus goes when the palette is gone: where it was, unless something has taken it
   * meanwhile, as a dialog above or the screen that a chosen row led to. The dialog is told to
   * leave it alone: it would look for something to tab to inside a heading.
   */
  const giveBack = useCallback(() => {
    const now = document.activeElement;
    const from = before.current;
    before.current = null;
    const inside = box.current?.closest('[role="dialog"]')?.contains(now) === true;
    const free = now === null || now === document.body || now === box.current || inside;
    if (free && from?.isConnected === true) focusStill(from);
    return false;
  }, []);

  /**
   * After a press on a button of the palette's own, as one of its filters: whoever pressed goes
   * on typing. The parts whose buttons do so are marked with `data-palette-part`.
   */
  const toBox = useCallback((event: MouseEvent<HTMLElement>) => {
    const pressed = event.target instanceof Element ? event.target : null;
    if (pressed?.closest("[data-palette-part]") != null) focusStill(box.current);
  }, []);

  /** Puts the caret at `at` in the box. */
  const caretTo = useCallback((at: number) => {
    box.current?.setSelectionRange(at, at);
  }, []);

  return [take, giveBack, toBox, caretTo] as const;
}

/** A press on the palette that is on nothing to press leaves the focus in the box. */
export function stayInBox(event: MouseEvent<HTMLElement>): void {
  if (event.target instanceof Element && event.target.closest("input, button") === null) {
    event.preventDefault();
  }
}

/** What the dialog puts before and after itself, to take Tab from its last stop to its first. */
const GUARD = "data-base-ui-focus-guard";

/**
 * Gives the focus back to what lost it, unless it went to another dialog, which is above this
 * one, or is on its way around the palette with Tab. The screen behind may ask for the focus
 * while the palette is open, as the heading of a screen does when a navigation ends there, and
 * the keys typed next would be nobody's.
 */
export function keepFocus({ target, relatedTarget, currentTarget }: FocusEvent<HTMLElement>): void {
  if (relatedTarget === null || currentTarget.contains(relatedTarget)) return;
  if (relatedTarget.hasAttribute(GUARD)) return;
  if (relatedTarget.closest('[role="dialog"], [role="alertdialog"]') === null) focusStill(target);
}
