import type { Editor } from "@tiptap/core";

import type { Store } from "../store";

/** Whether the caret or all of the marked text is in the block that begins there. */
export function isCaretIn({ state }: Editor, pos: number | undefined): boolean {
  const { $from, $to } = state.selection;
  return $from.depth > 0 && $from.sameParent($to) && $from.before(1) === pos;
}

/**
 * Opens the source of a block when the caret comes into it, by whatever way: nobody types where
 * nothing is seen. Returns how to stop that.
 */
export function openForCaret(
  editor: Editor,
  getPos: () => number | undefined,
  isOpen: Store<boolean>,
): () => void {
  const look = () => {
    if (!isOpen.get() && editor.view.hasFocus() && isCaretIn(editor, getPos())) isOpen.set(true);
  };
  editor.on("transaction", look);
  return () => editor.off("transaction", look);
}
