import type { Editor } from "@tiptap/core";

import { commentsOf } from "../comments/beside";
import { useCanEdit } from "../useCanEdit";
import { useEditorValue } from "../useEditorValue";

/** What this person may do with marked text: change how it looks, comment on it, both, or neither. */
export type MarkedMay = "all" | "edit" | "comment" | "nothing";

/** The same, followed: rights change while a page is open. */
export function useMarkedMay(editor: Editor): MarkedMay {
  const mayEdit = useCanEdit(editor);
  const mayComment = useEditorValue(editor, () => commentsOf(editor)?.shown().mayWrite ?? false);
  if (mayEdit) return mayComment ? "all" : "edit";
  return mayComment ? "comment" : "nothing";
}
