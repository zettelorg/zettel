import type { Editor } from "@tiptap/core";
import { useCallback, useSyncExternalStore } from "react";

import { canEdit } from "../steps";

/**
 * Whether the page may be changed, followed: a page can become one that may only be read while it
 * is open, and what is drawn for changing it goes then.
 */
export function useCanEdit(editor: Editor): boolean {
  const subscribe = useCallback(
    (notify: () => void) => {
      editor.on("update", notify);
      editor.on("transaction", notify);
      return () => {
        editor.off("update", notify);
        editor.off("transaction", notify);
      };
    },
    [editor],
  );
  return useSyncExternalStore(subscribe, () => canEdit(editor));
}
