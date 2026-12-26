import type { AnyExtension, EditorOptions } from "@tiptap/core";
import { Collaboration } from "@tiptap/extension-collaboration";
import type * as Y from "yjs";

import { blockEditing } from "../flat/editing";
import { createRandomId, type CreateId } from "../schema/ids";
import { BlockIdentity } from "./blockIdentity";
import { InlineIdentity } from "./inlineIdentity";
import type { MergeGuard } from "./mergeGuard";
import { TEXT_HOLDERS, TextSlots } from "./textSlots";
import { UndoRescue } from "./undoRescue";

/** The root of a page's text in its Yjs document. */
export const BODY_FIELD = "default";

export const bodyOf = (doc: Y.Doc): Y.XmlFragment => doc.getXmlFragment(BODY_FIELD);

/**
 * Undo deletes what the user added. These nodes stay while they still hold something somebody else
 * wrote. The binding's own list names only `paragraph`, which this schema does not have.
 */
const protectedNodes = new Set<string>([...TEXT_HOLDERS, "table", "tableRow"]);

/**
 * What the editor of a shared page consists of, without anything drawn around it. Everything that
 * arrives from others goes through the same guard, which belongs to the document.
 */
export const pageBody = (
  doc: Y.Doc,
  guard: MergeGuard,
  createId: CreateId = createRandomId,
): AnyExtension[] => [
  ...blockEditing(createId),
  Collaboration.configure({ document: doc, field: BODY_FIELD, yUndoOptions: { protectedNodes } }),
  BlockIdentity,
  InlineIdentity,
  TextSlots,
  UndoRescue.configure({ guard }),
];

/** Options the extensions above depend on. */
export const pageBodyOptions = {
  /**
   * Tiptap's keymap also installs `clearDocument`, which resets the attributes of an emptied, fully
   * selected page, even when somebody else emptied it. That removes the block ids, `UniqueIds` puts
   * new ones there, and the two repeat until the tab dies. `BaseKeys` has the keys.
   */
  enableCoreExtensions: { keymap: false },
  /** Without it, a tab with an older schema deletes for everybody what it does not know. */
  enableContentCheck: true,
} as const satisfies Partial<EditorOptions>;
