import type { Editor } from "@tiptap/core";
import { ySyncPluginKey } from "@tiptap/y-tiptap";
import type * as Y from "yjs";

/** The document an editor shows, or `null` for one that is shared with nobody. */
export const docOf = (editor: Editor): Y.Doc | null =>
  ySyncPluginKey.getState(editor.state)?.doc ?? null;
