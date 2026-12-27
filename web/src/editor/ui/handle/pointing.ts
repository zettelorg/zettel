import type { Editor } from "@tiptap/core";

import { canEdit, idAt } from "../steps";
import { watchDrags } from "./drag";
import { blockIndexOf, type HandleState } from "./held";
import { hold, type Pointing } from "./hover";
import { isBeside } from "./place";

const HANDLE = "[data-block-handle]";

/** The block on the line of the pointer: the margin beside a block belongs to it. */
function blockUnder(editor: Editor, { clientX, clientY }: MouseEvent): string | null {
  if (!isBeside(editor, clientX)) return null;
  const box = editor.view.dom.getBoundingClientRect();
  const inside = Math.min(Math.max(clientX, box.left + 2), box.right - 2);
  const index = blockIndexOf(editor, document.elementFromPoint(inside, clientY));
  return index === null ? null : idAt(editor, index);
}

/**
 * Follows the pointer and the drags that begin at the grip, for as long as the editor lives: the
 * handle stands at the block on the line of the pointer, and blocks that are dragged by it move.
 * It is the editor that listens, not the handle, which comes and goes.
 */
export function pointing(editor: Editor, state: HandleState): Pointing {
  const { held, dragged } = state;
  const drags = watchDrags(editor, state);
  let frame = 0;
  let last: MouseEvent | null = null;
  const place = () => {
    frame = 0;
    const event = last;
    // The handle stays where it is while its menu is open, and while its block is dragged.
    if (!event || held.get()?.menu || dragged.get()) return;
    // On its way to the handle the pointer leaves the block.
    if (event.target instanceof Element && event.target.closest(HANDLE)) return;
    hold(state, canEdit(editor) ? blockUnder(editor, event) : null);
  };
  const onMove = (event: MouseEvent) => {
    last = event;
    frame ||= requestAnimationFrame(place);
  };
  // A drag scrolls the page itself. The handle is what is dragged, so it stays, and the line that
  // shows where the blocks would land is drawn again where that place is now.
  const onScroll = () => {
    if (dragged.get()) drags.scrolled();
    else if (!held.get()?.menu) held.set(null);
  };
  document.addEventListener("mousemove", onMove, { passive: true });
  document.addEventListener("scroll", onScroll, { passive: true, capture: true });
  return {
    changed: drags.changed,
    destroy: () => {
      cancelAnimationFrame(frame);
      document.removeEventListener("mousemove", onMove);
      document.removeEventListener("scroll", onScroll, { capture: true });
      drags.destroy();
    },
  };
}
