import { type Editor, Extension } from "@tiptap/core";
import { Plugin } from "@tiptap/pm/state";

import { isTouch } from "../floating";
import { BlockSelection } from "../select/blockSelection";
import { blockWithId, canEdit, idAt } from "../steps";
import { type HandleState, isBlockDrag } from "./held";
import type { LazyHandle } from "./lazy";

/**
 * What follows the pointer and the drags of an editor, once it has been fetched. The editor tells
 * it when the page has changed under a drag, and ends it.
 */
export interface Pointing {
  changed: () => void;
  destroy: () => void;
}

/** Puts the handle at the block with that id, or takes it away. */
export function hold({ held }: HandleState, id: string | null): void {
  if (id !== (held.get()?.id ?? null)) held.set(id === null ? null : { id, menu: false });
}

/**
 * After every change of the editor. Whatever stays open knows its block by id and goes when the
 * block is gone: an open menu closes, a drag ends. Else writing takes the handle away, except on a
 * touch screen, where it stands at the block with the caret.
 *
 * A menu that was asked for before what draws it has come is given up by whoever goes on, in the
 * text or with the caret: it must not open under somebody's hands a moment later. Escape is such a
 * step too, since it chooses the block the caret is in.
 */
function settle(
  editor: Editor,
  state: HandleState,
  pointing: Pointing | null,
  changed: { doc: boolean; caret: boolean },
): void {
  const { held, dragged } = state;
  if (changed.doc && dragged.get()) pointing?.changed();
  if (dragged.get()) return;
  const now = held.get();
  if (now?.menu) {
    const isGone = changed.doc && blockWithId(editor, now.id) === null;
    const wentOn = pointing === null && (changed.doc || changed.caret);
    if (isGone || wentOn) held.set(null);
    return;
  }
  const { $head } = editor.state.selection;
  if (isTouch() && $head.depth > 0) hold(state, idAt(editor, $head.index(0)));
  else if (changed.doc) held.set(null);
}

/** The block the menu opens for from the keyboard: the one with the caret, or chosen last. */
function blockOfKeyboard(editor: Editor): string | null {
  const { selection } = editor.state;
  const index =
    selection instanceof BlockSelection ? selection.headIndex : selection.$head.index(0);
  return idAt(editor, index);
}

/**
 * Fetches what draws the handle as soon as the editor stands, so that it is there before anybody
 * reaches for it, and starts it when it has come. When it could not be fetched, writing goes on
 * without it, and it is asked for once more whenever the pointer comes to the text or presses it.
 */
function fetching(editor: Editor, state: HandleState, lazy: LazyHandle) {
  let pointing: Pointing | null = null;
  const giveUp = lazy.whenHere((parts) => {
    pointing = parts.pointing(editor, state);
  });
  const { dom } = editor.view;
  dom.addEventListener("pointerenter", lazy.demand);
  dom.addEventListener("pointerdown", lazy.demand);
  lazy.want();
  return {
    pointing: () => pointing,
    destroy: () => {
      giveUp();
      dom.removeEventListener("pointerenter", lazy.demand);
      dom.removeEventListener("pointerdown", lazy.demand);
      pointing?.destroy();
    },
  };
}

export interface HandleHoverOptions {
  state: HandleState | null;
  lazy: LazyHandle | null;
}

/**
 * Says which block the handle stands at: the one on the line of the pointer, which what is fetched
 * later follows. Writing takes the handle away, as the pointer is in the way of the text then. A
 * finger has no pointer to move, so on a touch screen the handle stands at the block with the
 * caret. A page that may only be read has no handle and no menu of a block: there is nothing in
 * them for its reader.
 *
 * What a key or a drop asks is answered here, in the editor's own file: the key that opens the
 * menu of a block, and a drop of blocks that the browser must not paste.
 */
export const HandleHover = Extension.create<HandleHoverOptions>({
  name: "handleHover",
  addOptions: () => ({ state: null, lazy: null }),
  addKeyboardShortcuts() {
    const { editor } = this;
    const { state, lazy } = this.options;
    return {
      "Mod-/": () => {
        const id = state && canEdit(editor) ? blockOfKeyboard(editor) : null;
        if (id === null) return false;
        state?.held.set({ id, menu: true });
        // The menu hangs from the handle: asked for again here, if it could not be fetched.
        lazy?.demand();
        return true;
      },
    };
  },
  addProseMirrorPlugins() {
    const { editor } = this;
    const { state, lazy } = this.options;
    if (!state || !lazy) return [];
    return [
      new Plugin({
        view: () => {
          const fetched = fetching(editor, state, lazy);
          return {
            update: (view, before) => {
              if (!canEdit(editor)) {
                state.held.set(null);
                return;
              }
              const changed = {
                doc: view.state.doc !== before.doc,
                caret: !view.state.selection.eq(before.selection),
              };
              settle(editor, state, fetched.pointing(), changed);
            },
            destroy: fetched.destroy,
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
