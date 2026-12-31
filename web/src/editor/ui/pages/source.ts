import { type Editor, getNodeType, type JSONContent } from "@tiptap/core";
import type { Node, Schema } from "@tiptap/pm/model";
import type { Command, EditorState } from "@tiptap/pm/state";
import { FileText } from "lucide-react";

import type { PageId } from "@/api/types";
import { showToast } from "@/ui";

import { createRandomId } from "../../schema/ids";
import { type FlatBlock, idOf, indexAt, readBlocks } from "../../flat/model";
import type { PersonEntry } from "../people/directory";
import { asOneStep, belowFamily, canEdit, runAsStep, type StepName } from "../steps";
import type { Entry, Source } from "../suggest/suggest";
import { type PageDirectory, type PageEntry, UNTITLED } from "./directory";

/** Puts a piece where the words were typed, with a space to go on behind it, as one step. */
const putting =
  (step: StepName, piece: () => JSONContent): Entry["pick"] =>
  (asked, editor) => {
    asOneStep(editor, step, () => {
      editor
        .chain()
        .focus()
        .insertContentAt(asked, [piece(), { type: "text", text: " " }])
        .run();
    });
  };

const toEntry = ({ id, title, icon, place }: PageEntry): Entry => ({
  id,
  label: title || UNTITLED,
  hint: place,
  group: "Pages",
  icon: icon ?? FileText,
  shortcut: null,
  pick: putting("pageLink", () => ({ type: "pageLink", attrs: { pageId: id } })),
});

/** The sign beside a person is the one that the mention begins with. */
const toPerson = ({ id, name, hint }: PersonEntry): Entry => ({
  id,
  label: name,
  hint,
  group: "People",
  icon: "@",
  shortcut: null,
  // Each mention has a name of its own: the same person twice is two mentions.
  pick: putting("mention", () => ({
    type: "mention",
    attrs: { id: createRandomId(), userId: id },
  })),
});

/**
 * The menus behind "[[" and "@": the pages of the workspace, found by their titles, and behind "@"
 * its people first, as far as they are known.
 */
export function pageSources(pages: PageDirectory): Source[] {
  const { people } = pages;
  const found = (query: string) => pages.search(query).map(toEntry);
  return [
    { name: "pages", sign: "[[", label: "Pages", entries: found },
    {
      name: "people",
      sign: "@",
      label: "People and pages",
      entries: (query) => [...(people?.search(query).map(toPerson) ?? []), ...found(query)],
    },
  ];
}

/** Opens the menu of pages at the caret, as if "[[" had been typed. Not on a page that may only be read. */
export const askForPage = (editor: Editor): void => {
  if (canEdit(editor)) editor.chain().focus().insertContent("[[").run();
};

/** The block of the page that the selection begins in: for a caret in a table, the table. */
function blockAt({ doc, selection }: EditorState): FlatBlock | null {
  return readBlocks(doc)[indexAt(doc, selection.from)] ?? null;
}

/** The block of a page, and a line below it to go on writing in where there would be none. */
const pageBlocks = (schema: Schema, pageId: PageId, indent: number, withLine: boolean): Node[] => [
  getNodeType("pageBlock", schema).create({ pageId, indent }),
  ...(withLine ? [getNodeType("textBlock", schema).create({ indent })] : []),
];

/**
 * Puts the block of a page beside the block with that id, wherever that is by now: above an empty
 * line, below anything else and what is under it, and at the end of the page when the block is
 * gone. It is put there by position. The caret and what is selected stay where the person has them
 * by then, and the page is not scrolled.
 */
const putBeside =
  (id: string | null, pageId: PageId): Command =>
  (state, dispatch) => {
    const blocks = readBlocks(state.doc);
    const block = blocks.find(({ node }) => id !== null && idOf(node) === id);
    if (!block) {
      const end = state.doc.content.size;
      dispatch?.(state.tr.insert(end, pageBlocks(state.schema, pageId, 0, false)));
      return true;
    }
    const isEmpty = block.node.isTextblock && block.node.content.size === 0;
    const nodes = pageBlocks(state.schema, pageId, block.indent, !isEmpty);
    dispatch?.(state.tr.insert(isEmpty ? block.pos : belowFamily(blocks, block), nodes));
    return true;
  };

/**
 * "Sub-page": the page is made first, and its block only when there is a page to show. The block
 * goes beside the one it was asked in, found by its id. Nobody waits for the page: the person may
 * be writing elsewhere when it is there.
 */
export async function addSubpage(editor: Editor, pages: PageDirectory): Promise<void> {
  if (!canEdit(editor)) return;
  const asked = blockAt(editor.state);
  const from = asked ? idOf(asked.node) : null;
  try {
    const pageId = await pages.createSubpage();
    runAsStep(editor, "subpage", putBeside(from, pageId));
  } catch {
    showToast({ title: "The page could not be made", tone: "danger" });
  }
}
