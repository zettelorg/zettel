import type { Editor } from "@tiptap/core";

import type { TextComments } from "./talk";

const beside = new WeakMap<Editor, TextComments>();

/** The comments beside the text of an editor. `null` where none are shown, or not yet. */
export const commentsOf = (editor: Editor): TextComments | null => beside.get(editor) ?? null;

/** Says which they are. Whoever draws by them is told of every change of them with a transaction. */
export const putBeside = (editor: Editor, comments: TextComments): void => {
  beside.set(editor, comments);
};
