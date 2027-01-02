/**
 * **Nothing of a formula is where nobody can reach it.** What one draws is cut off at the edge of its element, so that no formula
 * lies over the page around it. But it can be wider than the line that it stands in, and it can draw beside its own box: `\llap`
 * to the left, `\smash` above. So its element gets room for what is beside the box, and where the line has none it scrolls.
 */
export const SCROLLS = "Formula. The arrow keys scroll it.";

/** How wide the place is that a formula stands in: that of the nearest element around it that is no part of a line. */
function roomAround(place: HTMLElement): number {
  let around = place.parentElement;
  while (around?.parentElement && getComputedStyle(around).display === "inline") {
    around = around.parentElement;
  }
  if (!around) return Infinity;
  const { paddingLeft, paddingRight } = getComputedStyle(around);
  return around.clientWidth - Number.parseFloat(paddingLeft) - Number.parseFloat(paddingRight);
}

/** Where the sides of something are, in the window. */
interface Box {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

/** The part of the element that the formula has for itself, from where it begins when nothing is scrolled. */
function innerOf(place: HTMLElement): Box {
  const { left, top, right, bottom } = place.getBoundingClientRect();
  const style = getComputedStyle(place);
  const { scrollLeft, scrollTop } = place;
  return {
    left: left + Number.parseFloat(style.paddingLeft) - scrollLeft,
    top: top + Number.parseFloat(style.paddingTop) - scrollTop,
    right: right - Number.parseFloat(style.paddingRight) - scrollLeft,
    bottom: bottom - Number.parseFloat(style.paddingBottom) - scrollTop,
  };
}

/** All that the formula draws. */
function drawnBy(math: Element): Box {
  const { left, top, right, bottom } = math.getBoundingClientRect();
  const all = { left, top, right, bottom };
  for (const element of math.querySelectorAll("*")) {
    const one = element.getBoundingClientRect();
    if (one.width === 0 && one.height === 0) continue;
    all.left = Math.min(all.left, one.left);
    all.top = Math.min(all.top, one.top);
    all.right = Math.max(all.right, one.right);
    all.bottom = Math.max(all.bottom, one.bottom);
  }
  return all;
}

/** For the keyboard as well, but not in a text that is written: there the caret opens its source. */
function tellScrolling(place: HTMLElement): void {
  const { scrollWidth, clientWidth, scrollHeight, clientHeight } = place;
  const scrolls = scrollWidth > clientWidth + 1 || scrollHeight > clientHeight + 1;
  if (scrolls && place.closest('[contenteditable="true"]') === null) {
    place.tabIndex = 0;
    place.setAttribute("role", "group");
    place.setAttribute("aria-label", SCROLLS);
  } else {
    for (const name of ["tabindex", "role", "aria-label"]) place.removeAttribute(name);
  }
}

/** How often one is looked at again after it got more room: an engine can lay it out in another way then. */
const MOST_LOOKS = 4;

function fit(place: HTMLElement, looks = 0): void {
  const math = place.querySelector("math");
  // One that is not drawn now, as in a part that is folded, is looked at when it is.
  if (!math || place.getClientRects().length === 0) return;
  const [inner, drawn] = [innerOf(place), drawnBy(math)];
  const isWide = drawn.right - drawn.left > roomAround(place) + 1;
  place.toggleAttribute("data-wide", isWide);
  const room = {
    left: inner.left - drawn.left,
    top: inner.top - drawn.top,
    // What is on the right of something that scrolls is scrolled to. On the left of its beginning nothing ever is.
    right: isWide ? 0 : drawn.right - inner.right,
    // A high one on a line of its own scrolls as well.
    bottom: drawn.bottom - Math.max(inner.bottom, math.getBoundingClientRect().bottom),
  };
  let isOther = false;
  for (const [side, size] of Object.entries(room)) {
    const [name, next] = [`--beyond-${side}`, `${Math.max(0, Math.ceil(size - 0.5))}px`];
    isOther ||= place.style.getPropertyValue(name) !== next;
    place.style.setProperty(name, next);
  }
  tellScrolling(place);
  if (isOther && looks < MOST_LOOKS) requestAnimationFrame(() => fit(place, looks + 1));
}

/** The formulas that there are now. */
const places = new Set<HTMLElement>();

/** Looks again whenever a formula gets another size, as with another width of the window. */
const sizes =
  typeof ResizeObserver === "undefined"
    ? null
    : new ResizeObserver((entries) => {
        for (const { target } of entries) if (target instanceof HTMLElement) fit(target);
      });

// The font of formulas comes after the first of them. What is drawn beside a box changes then, and the box may not.
if (sizes !== null && "fonts" in document) {
  document.fonts.addEventListener("loadingdone", () => places.forEach((place) => fit(place)));
}

/** Keeps all of a formula within reach for as long as it is there. Returns how to stop. */
export function keepInReach(place: HTMLElement): () => void {
  places.add(place);
  sizes?.observe(place);
  return () => {
    places.delete(place);
    sizes?.unobserve(place);
  };
}
