import type { Editor } from "@tiptap/core";

/**
 * **The one door by which the text gets the keyboard**, as `lib/focus.ts` is for everything else. The view stays where
 * it is, wherever the caret is: who closes a menu in the middle of a long page has asked for nothing else. The next letter
 * shows the caret, and a change that somebody has to see says so itself (`tr.scrollIntoView()`).
 *
 * Tiptap's own command `focus` scrolls to the caret, and a moment later, so nobody calls that.
 */
export const focusText = ({ view }: Pick<Editor, "view">): void => view.focus();
