import type { AnyExtension, EditorOptions } from "@tiptap/core";
import { Collaboration } from "@tiptap/extension-collaboration";
import * as Y from "yjs";

import { blockEditing } from "../flat/editing";
import { createRandomId, type CreateId } from "../schema/ids";
import { BlockIdentity } from "./blockIdentity";
import { CaretKeeper } from "./caretKeeper";
import { Composition, CompositionGate } from "./composition";
import { watchEdits } from "./edits";
import { Followed } from "./followed";
import { InlineIdentity } from "./inlineIdentity";
import { MergeGuard } from "./mergeGuard";
import { TEXT_HOLDERS, TextSlots } from "./textSlots";
import { UndoRescue } from "./undoRescue";
import { WholeCaret } from "./wholeCaret";
import { WholeCharacters } from "./wholeCharacters";

/** The root of a page's text in its Yjs document. */
export const BODY_FIELD = "default";

export const bodyOf = (doc: Y.Doc): Y.XmlFragment => doc.getXmlFragment(BODY_FIELD);

/**
 * Undo deletes what the user added. These nodes stay while they still hold something somebody else
 * wrote. The binding's own list names only `paragraph`, which this schema does not have.
 */
const protectedNodes = new Set<string>([...TEXT_HOLDERS, "table", "tableRow"]);

/**
 * A document for a page, under another client id than the one it replaces. The first one's changes are
 * known to everybody by that id and a number, and the new one would use the same numbers again.
 */
export function createBody(former: Y.Doc | null, create = () => new Y.Doc()): Y.Doc {
  for (;;) {
    const doc = create();
    if (doc.clientID !== former?.clientID) return doc;
    doc.destroy();
  }
}

/** What the editor of a shared page is made of, without anything drawn around it. */
export interface PageBody {
  /** Everything that arrives from others goes through it. */
  guard: MergeGuard;
  /** When to give it that: not while somebody composes a word with an input method. */
  gate: CompositionGate;
  extensions: AnyExtension[];
}

export function openBody(doc: Y.Doc, createId: CreateId = createRandomId): PageBody {
  const guard = new MergeGuard(bodyOf(doc), { createId });
  const gate = new CompositionGate();
  const extensions = [
    ...blockEditing(createId),
    Collaboration.configure({
      document: doc,
      field: BODY_FIELD,
      yUndoOptions: { protectedNodes },
    }),
    watchEdits((write) => guard.expect(write)),
    BlockIdentity,
    WholeCharacters,
    InlineIdentity,
    TextSlots,
    UndoRescue.configure({ guard }),
    CaretKeeper.configure({ guard, body: bodyOf(doc) }),
    Followed.configure({ guard }),
    WholeCaret,
    Composition.configure({ gate }),
  ];
  return { guard, gate, extensions };
}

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
