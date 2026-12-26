import type { Editor } from "@tiptap/core";
import type { EditorState } from "@tiptap/pm/state";
import { useCallback, useSyncExternalStore } from "react";

/**
 * Something read from the editor's state, such as the state of a plugin. The component draws again
 * only when `read` gives another value, so it has to give the same object for the same state:
 * a key press in a long page asks every reader, and none of them may do any work for it.
 */
export function useEditorValue<T>(editor: Editor, read: (state: EditorState) => T): T {
  const subscribe = useCallback(
    (notify: () => void) => {
      editor.on("transaction", notify);
      return () => {
        editor.off("transaction", notify);
      };
    },
    [editor],
  );
  return useSyncExternalStore(subscribe, () => read(editor.state));
}
