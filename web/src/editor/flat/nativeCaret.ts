import { Extension } from "@tiptap/core";
import { Plugin, type Transaction } from "@tiptap/pm/state";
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

/**
 * While something is selected that the browser cannot show as selected, such as a whole block, ProseMirror listens to the
 * document for another selection. It compares with a copy of the one that there was, which never changes, so it listens for
 * good: a page that was closed stayed in memory with its whole text, one for each page on which a block was selected.
 *
 * `hideSelectionGuard` is not part of the public interface of prosemirror-view.
 */
function stopListening(view: EditorView): void {
  const input: unknown = Reflect.get(view, "input");
  if (typeof input !== "object" || input === null) return;
  const { ownerDocument } = view.dom;
  const listener: unknown = Reflect.get(input, "hideSelectionGuard");
  const stop: unknown = Reflect.get(ownerDocument, "removeEventListener");
  if (typeof stop === "function") Reflect.apply(stop, ownerDocument, ["selectionchange", listener]);
}

/**
 * Whether it only draws something: the caret of somebody else, or colours for code. It carries the caret
 * that ProseMirror knew when it was made. When the page gets the focus, ProseMirror is the one that knows
 * where the caret belongs, and the browser has it at the start.
 */
function onlyDraws(tr: Transaction): boolean {
  const isFocus = tr.getMeta("focus") !== undefined || tr.getMeta("blur") !== undefined;
  return !tr.docChanged && !tr.selectionSet && !isFocus;
}

export const NativeCaret = Extension.create({
  name: "nativeCaret",
  addProseMirrorPlugins: () => [
    new Plugin({
      props: { handleDOMEvents: { keydown: (view) => forgetFocus(view) } },
      view: (view) => ({ destroy: () => stopListening(view) }),
    }),
  ],
  dispatchTransaction({ transaction, next }) {
    const { view } = this.editor;
    // While a word is composed, the caret belongs to the input method.
    if (onlyDraws(transaction) && !view.composing) {
      readCaret(view);
      const { selection } = view.state;
      const { storedMarks } = transaction;
      if (!selection.eq(transaction.selection)) {
        transaction.setSelection(selection).setStoredMarks(storedMarks);
      }
    }
    next(transaction);
  },
});
