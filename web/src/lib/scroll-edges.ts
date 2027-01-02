/** How near an edge the pointer starts to scroll, and how fast at the very edge, in pixels for each frame of `FRAME` ms. */
const ZONE = 36;
const SPEED = 14;
const FRAME = 1000 / 60;
/** After a break, such as a list that is drawn for long, nothing jumps by more than so many frames. */
const MOST = 6;

/** How far to scroll now, for a pointer at `y` over something that reaches from `top` to `bottom`. */
export function stepAt(y: number, { top, bottom }: Pick<DOMRect, "top" | "bottom">): number {
  const over = Math.max(0, ZONE - (bottom - y));
  const under = Math.max(0, ZONE - (y - top));
  return (Math.min(ZONE, over) - Math.min(ZONE, under)) * (SPEED / ZONE);
}

/** From where to where all of them are in view: what is inside another one can reach out of it. */
function seenOf(scrollers: readonly HTMLElement[]): Pick<DOMRect, "top" | "bottom"> {
  const boxes = scrollers.map((element) => element.getBoundingClientRect());
  return {
    top: Math.max(...boxes.map(({ top }) => top)),
    bottom: Math.min(...boxes.map(({ bottom }) => bottom)),
  };
}

/**
 * Scrolls while something is dragged and the pointer is near an upper or a lower edge, until the result is called. Of several
 * that lie in each other, the innermost that can still go that way is scrolled: `scrollers` has that one first.
 */
export function scrollNearEdges(
  scrollers: () => readonly HTMLElement[],
  pointer: { y: number | null },
): () => void {
  let last = performance.now();
  let frame = requestAnimationFrame(function step(now) {
    const { y } = pointer;
    // By the time that has passed: a screen that draws twice as often is no twice as fast.
    const frames = Math.min(MOST, Math.max(0, now - last) / FRAME);
    last = now;
    if (y !== null) {
      const all = scrollers();
      const by = stepAt(y, seenOf(all)) * frames;
      all.some((element) => {
        const before = element.scrollTop;
        if (by !== 0) element.scrollTop += by;
        return element.scrollTop !== before;
      });
    }
    frame = requestAnimationFrame(step);
  });
  return () => cancelAnimationFrame(frame);
}

/** The element and all around it that can be scrolled up and down, the innermost first. */
export function scrollersAround(element: HTMLElement | null): HTMLElement[] {
  const found: HTMLElement[] = [];
  for (let at = element; at !== null; at = at.parentElement) {
    const { overflowY } = getComputedStyle(at);
    const isScroller = overflowY === "auto" || overflowY === "scroll";
    if (isScroller && at.scrollHeight > at.clientHeight) found.push(at);
  }
  return found;
}
