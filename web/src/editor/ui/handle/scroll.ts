/** How near the top or the bottom edge a dragging pointer scrolls the page, in pixels. */
const EDGE = 56;

/** How far the page scrolls in one frame at most, with the pointer at the very edge. */
const FASTEST = 22;

/** The element that scrolls the page the editor is in: the nearest one around it that can. */
export function scrollerOf(element: Element): Element {
  for (let parent = element.parentElement; parent; parent = parent.parentElement) {
    const { overflowY } = getComputedStyle(parent);
    const scrolls = overflowY === "auto" || overflowY === "scroll";
    if (scrolls && parent.scrollHeight > parent.clientHeight) return parent;
  }
  return document.scrollingElement ?? document.documentElement;
}

/** The part of the scrolling element that is on the screen, from its top to its bottom. */
function shownPart(scroller: Element): { top: number; bottom: number } {
  if (scroller === document.scrollingElement) return { top: 0, bottom: window.innerHeight };
  const { top, bottom } = scroller.getBoundingClientRect();
  return { top: Math.max(top, 0), bottom: Math.min(bottom, window.innerHeight) };
}

/**
 * How far to scroll in one frame for a pointer at the height `y` between `top` and `bottom`: not at
 * all in the middle, and faster the nearer the pointer is to an edge. Negative is upwards.
 */
export function edgeSpeed(y: number, top: number, bottom: number): number {
  const reach = Math.min(EDGE, (bottom - top) / 3);
  if (reach <= 0) return 0;
  const above = Math.min((top + reach - y) / reach, 1);
  const below = Math.min((y - (bottom - reach)) / reach, 1);
  if (above > 0) return -Math.ceil(above * FASTEST);
  return below > 0 ? Math.ceil(below * FASTEST) : 0;
}

/** Scrolls what the page scrolls in by one frame's worth, for a pointer at the height `y`. */
function scrollFor(page: Element, y: number): void {
  const scroller = scrollerOf(page);
  const { top, bottom } = shownPart(scroller);
  const by = edgeSpeed(y, top, bottom);
  if (by !== 0) scroller.scrollTop += by;
}

/**
 * Scrolls the page while something is dragged near its top or bottom edge, so that a block can be
 * taken further than the screen shows. `pointerY` is asked every frame from `start` to `stop`, and
 * is `null` for as long as the pointer has not moved: a block taken near an edge stays where it is.
 */
export function edgeScroll(page: Element, pointerY: () => number | null) {
  let frame = 0;
  const step = () => {
    const y = pointerY();
    if (y !== null) scrollFor(page, y);
    frame = requestAnimationFrame(step);
  };
  return {
    start: () => {
      frame ||= requestAnimationFrame(step);
    },
    stop: () => {
      cancelAnimationFrame(frame);
      frame = 0;
    },
  };
}
