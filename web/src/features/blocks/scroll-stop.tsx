import type { KeyboardEvent } from "react";

/** How far one key scrolls, in pixels: across, and down. */
const STEPS: Record<string, readonly [number, number]> = {
  ArrowLeft: [-48, 0],
  ArrowRight: [48, 0],
  ArrowUp: [0, -48],
  ArrowDown: [0, 48],
  PageUp: [0, -480],
  PageDown: [0, 480],
};

function scroll(event: KeyboardEvent<HTMLButtonElement>): void {
  const step = STEPS[event.key];
  const area = event.currentTarget.closest("[data-scrolls]");
  if (step === undefined || !area) return;
  const [left, top] = step;
  // What only scrolls sideways leaves up and down to the page around it.
  if (top !== 0 && area.scrollHeight <= area.clientHeight) return;
  event.preventDefault();
  area.scrollBy({ left, top });
}

/**
 * Where the Tab key stops in something that scrolls and may hold nothing else to stop at: a table
 * that is wider than the page, a long text in a dialog. From it the arrow keys scroll. Put it
 * first into the element that scrolls, and give that element `data-scrolls`, which also makes it
 * show the focus. There is nothing to see of the stop itself.
 */
export function ScrollStop({ label }: { label: string }) {
  return <button type="button" aria-label={label} className="rb-stop sr-only" onKeyDown={scroll} />;
}
