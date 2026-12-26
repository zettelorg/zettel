import { type Editor, Extension } from "@tiptap/core";
import { Plugin } from "@tiptap/pm/state";

import { BlockSelection } from "../select/blockSelection";
import { blockIndexOf, type HandleState } from "./held";

/** How far beside the text the pointer still means the block on its line. */
const REACH = 72;

const HANDLE = "[data-block-handle]";

/** The block on the line of the pointer: the margin beside a block belongs to it. */
function blockUnder(editor: Editor, { clientX, clientY }: MouseEvent): number | null {
  const box = editor.view.dom.getBoundingClientRect();
  if (clientX < box.left - REACH || clientX > box.right + REACH) return null;
  const inside = Math.min(Math.max(clientX, box.left + 2), box.right - 2);
  return blockIndexOf(editor, document.elementFromPoint(inside, clientY));
}

function follow(editor: Editor, { held }: HandleState) {
  let frame = 0;
  let last: MouseEvent | null = null;
  const settle = () => {
    frame = 0;
    const event = last;
    if (!event || held.get()?.menu) return;
    // On its way to the handle the pointer leaves the block.
    if (event.target instanceof Element && event.target.closest(HANDLE)) return;
    const index = blockUnder(editor, event);
    if (index !== held.get()?.index) held.set(index === null ? null : { index, menu: false });
  };
  const onMove = (event: MouseEvent) => {
    last = event;
    frame ||= requestAnimationFrame(settle);
  };
  const hide = () => {
    if (!held.get()?.menu) held.set(null);
  };
  document.addEventListener("mousemove", onMove, { passive: true });
  document.addEventListener("scroll", hide, { passive: true, capture: true });
  return {
    hide,
    destroy: () => {
      cancelAnimationFrame(frame);
      document.removeEventListener("mousemove", onMove);
      document.removeEventListener("scroll", hide, { capture: true });
    },
  };
}

const isTouch = (): boolean => window.matchMedia("(pointer: coarse)").matches;

/**
 * Says which block the handle stands at: the one on the line of the pointer. Writing takes the
 * handle away, as the pointer is in the way of the text then. A finger has no pointer to move, so
 * on a touch screen the handle stands at the block with the caret.
 */
export const HandleHover = Extension.create<{ state: HandleState | null }>({
  name: "handleHover",
  addOptions: () => ({ state: null }),
  addKeyboardShortcuts() {
    const { editor } = this;
    const { state } = this.options;
    return {
      // The menu of the block with the caret, or of the block that was chosen last.
      "Mod-/": () => {
        const { selection } = editor.state;
        const index =
          selection instanceof BlockSelection ? selection.headIndex : selection.$head.index(0);
        state?.held.set({ index, menu: true });
        return state !== null;
      },
    };
  },
  addProseMirrorPlugins() {
    const { editor } = this;
    const { state } = this.options;
    if (!state) return [];
    return [
      new Plugin({
        view: () => {
          const following = follow(editor, state);
          return {
            update: (view, before) => {
              const { doc, selection } = view.state;
              if (isTouch() && selection.$head.depth > 0) {
                const index = selection.$head.index(0);
                if (state.held.get()?.index !== index) state.held.set({ index, menu: false });
              } else if (doc !== before.doc && state.dragged.get() === null) following.hide();
            },
            destroy: following.destroy,
          };
        },
        props: {
          // A block that is dragged by its handle is moved by the handle, not pasted by the browser.
          handleDrop: () => state.dragged.get() !== null,
        },
      }),
    ];
  },
});
