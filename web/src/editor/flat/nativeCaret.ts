import { Extension } from "@tiptap/core";
import { Plugin } from "@tiptap/pm/state";
import type { EditorView } from "@tiptap/pm/view";

/**
 * Home, End, the arrow keys and Page Up move the caret in the browser, which tells it a moment later.
 * If the page is drawn before that, as when a change of somebody else arrives, ProseMirror puts the
 * caret back to where it knows it. To be called before such a change, so that it reads it first.
 */
export function readCaret({ dom }: EditorView): void {
  dom.ownerDocument.dispatchEvent(new Event("selectionchange"));
}

/**
 * ProseMirror takes a caret at the start of the page for one that the browser has lost, if the page
 * got the focus less than 200 ms before, and puts it back. After a click, somebody who presses Home and
 * goes on typing would write where they clicked. A key moves a caret that nobody has lost.
 *
 * `lastFocus` is not part of the public interface of prosemirror-view.
 */
function forgetFocus(view: EditorView): void {
  const input: unknown = Reflect.get(view, "input");
  if (typeof input === "object" && input !== null) Reflect.set(input, "lastFocus", 0);
}

export const NativeCaret = Extension.create({
  name: "nativeCaret",
  addProseMirrorPlugins: () => [
    new Plugin({ props: { handleDOMEvents: { keydown: (view) => forgetFocus(view) } } }),
  ],
});
