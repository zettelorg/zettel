import { type Editor, Extension } from "@tiptap/core";
import { Plugin } from "@tiptap/pm/state";

import { isTouch } from "../floating";
import { BlockSelection } from "../select/blockSelection";
import { blockWithId, canEdit, idAt } from "../steps";
import { type Drags, isBlockDrag, watchDrags } from "./drag";
import { blockIndexOf, type HandleState } from "./held";

/** How far beside the text the pointer still means the block on its line. */
const REACH = 72;

const HANDLE = "[data-block-handle]";

/** The block on the line of the pointer: the margin beside a block belongs to it. */
function blockUnder(editor: Editor, { clientX, clientY }: MouseEvent): string | null {
  const box = editor.view.dom.getBoundingClientRect();
  if (clientX < box.left - REACH || clientX > box.right + REACH) return null;
  const inside = Math.min(Math.max(clientX, box.left + 2), box.right - 2);
  const index = blockIndexOf(editor, document.elementFromPoint(inside, clientY));
  return index === null ? null : idAt(editor, index);
}

/** Puts the handle at the block with that id, or takes it away. */
function hold({ held }: HandleState, id: string | null): void {
  if (id !== (held.get()?.id ?? null)) held.set(id === null ? null : { id, menu: false });
}

function follow(editor: Editor, state: HandleState, drags: Drags) {
  const { held, dragged } = state;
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
    destroy: () => {
      cancelAnimationFrame(frame);
      document.removeEventListener("mousemove", onMove);
      document.removeEventListener("scroll", onScroll, { capture: true });
    },
  };
}

/**
 * After every change of the editor. Whatever stays open knows its block by id and goes when the
 * block is gone: an open menu closes, a drag ends. Else writing takes the handle away, except on a
 * touch screen, where it stands at the block with the caret.
 */
function settle(editor: Editor, state: HandleState, drags: Drags, isChanged: boolean): void {
  const { held, dragged } = state;
  if (isChanged && dragged.get()) drags.changed();
  if (dragged.get()) return;
  const now = held.get();
  if (now?.menu) {
    if (isChanged && blockWithId(editor, now.id) === null) held.set(null);
    return;
  }
  const { $head } = editor.state.selection;
  if (isTouch() && $head.depth > 0) hold(state, idAt(editor, $head.index(0)));
  else if (isChanged) held.set(null);
}

/** The block the menu opens for from the keyboard: the one with the caret, or chosen last. */
function blockOfKeyboard(editor: Editor): string | null {
  const { selection } = editor.state;
  const index =
    selection instanceof BlockSelection ? selection.headIndex : selection.$head.index(0);
  return idAt(editor, index);
}

/**
 * Says which block the handle stands at: the one on the line of the pointer. Writing takes the
 * handle away, as the pointer is in the way of the text then. A finger has no pointer to move, so
 * on a touch screen the handle stands at the block with the caret. A page that may only be read
 * has no handle and no menu of a block: there is nothing in them for its reader.
 */
export const HandleHover = Extension.create<{ state: HandleState | null }>({
  name: "handleHover",
  addOptions: () => ({ state: null }),
  addKeyboardShortcuts() {
    const { editor } = this;
    const { state } = this.options;
    return {
      "Mod-/": () => {
        const id = state && canEdit(editor) ? blockOfKeyboard(editor) : null;
        if (id !== null) state?.held.set({ id, menu: true });
        return id !== null;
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
          const drags = watchDrags(editor, state);
          const following = follow(editor, state, drags);
          return {
            update: (view, before) => {
              if (canEdit(editor)) settle(editor, state, drags, view.state.doc !== before.doc);
              else state.held.set(null);
            },
            destroy: () => {
              following.destroy();
              drags.destroy();
            },
          };
        },
        props: {
          // Blocks that are dragged by their handle are moved by the handle, not pasted by the browser.
          handleDrop: (_view, event) => isBlockDrag(event),
        },
      }),
    ];
  },
});
