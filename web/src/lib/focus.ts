/**
 * **The one door by which the app gives the keyboard to an element**, and eslint refuses every other. The view of a page
 * moves only when somebody has asked for that, and a browser moves it for every `focus()` that says nothing about it: an
 * element that is out of sight then comes to the middle of the window. So whoever gives the focus says which it is.
 */
type Target = HTMLElement | null | undefined;

/** The keyboard goes there, and the view stays: to what had it before, or to what stands in for something that is gone. */
export const focusStill = (target: Target): void => target?.focus({ preventScroll: true });

/** Somebody goes there, with a key or because they have to do something there: it is shown, by no more than that takes. */
export function focusShown(target: Target): void {
  focusStill(target);
  bringIntoView(target);
}

/** Shows an element that is out of sight, and moves nothing for one that is not. */
export const bringIntoView = (target: Element | null | undefined): void =>
  target?.scrollIntoView({ block: "nearest", inline: "nearest" });

/** Brings the beginning of something to the top of the window, where it is read on from. */
export const leadToTop = (target: Element | null | undefined): void =>
  target?.scrollIntoView({ block: "start" });

/** Brings what somebody has followed a link to into the middle, where they look for it. */
export const leadThere = (target: Element | null | undefined): void =>
  target?.scrollIntoView({ block: "center" });
