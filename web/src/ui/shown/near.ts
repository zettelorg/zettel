/** How far above and below the screen something is near it: as much again as the reader sees. */
const AROUND = "100% 0px";

/** The element that scrolls what is in `element`, or `null` for the window itself. */
function scrollerAround(element: Element): Element | null {
  for (let parent = element.parentElement; parent; parent = parent.parentElement) {
    if (parent === document.body) return null;
    if (/auto|scroll/.test(getComputedStyle(parent).overflowY)) return parent;
  }
  return null;
}

/** Elements that are watched until they are gone or nobody asks any more. */
export interface NearWatch {
  watch: (element: Element) => void;
  /** Nothing is watched any more. */
  stop: () => void;
}

/**
 * Says of each watched element when it comes near the screen and when it is far again: for what costs time that is
 * lost on a text nobody looks at. `inside` is where they all are. Where a browser cannot tell, each is near at once.
 */
export function watchNear(
  inside: Element,
  tell: (element: Element, isNear: boolean) => void,
): NearWatch {
  if (typeof IntersectionObserver === "undefined") {
    return { watch: (element) => tell(element, true), stop: () => undefined };
  }
  const observer = new IntersectionObserver(
    (entries) => {
      for (const { target, isIntersecting } of entries) tell(target, isIntersecting);
    },
    // The margin counts only around what scrolls: a text in a part of the window is cut off at the edge of that part.
    { root: scrollerAround(inside), rootMargin: AROUND },
  );
  return {
    watch: (element) => observer.observe(element),
    stop: () => observer.disconnect(),
  };
}
