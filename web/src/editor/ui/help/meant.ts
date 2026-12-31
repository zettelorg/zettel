/** A place in the window. */
type Place = Pick<DOMRect, "left" | "right" | "top" | "bottom">;

const isIn = (place: Place, { clientX: x, clientY: y }: MouseEvent): boolean =>
  x >= place.left && x <= place.right && y >= place.top && y <= place.bottom;

/**
 * For the buttons that come when a suggestion is there, under a mouse that was on "Stop" at that moment. **A press of a
 * mouse that has not moved away from there is still meant for "Stop"**, and does nothing. The next one is meant as it is.
 * A finger rests on nothing, so on a phone something harmless stands there (`help.css`).
 */
export function onlyWhatIsMeant(buttons: HTMLElement, stop: Place): () => void {
  // Nobody has seen it where it has no size.
  if (stop.left === stop.right) return () => undefined;
  const { ownerDocument: page } = buttons;
  let isStop = false;
  const ends = new AbortController();
  const { signal } = ends;
  const on = <Name extends keyof DocumentEventMap>(
    name: Name,
    hear: (event: DocumentEventMap[Name]) => void,
  ) => page.addEventListener(name, hear, { capture: true, signal });
  on("pointermove", (event) => {
    if (!isIn(stop, event) && !isStop) ends.abort();
  });
  on("pointerdown", (event) => {
    if (isIn(stop, event)) isStop = true;
    else ends.abort();
  });
  on("click", (event) => {
    if (!isStop) return;
    event.preventDefault();
    event.stopPropagation();
    ends.abort();
  });
  return () => ends.abort();
}
