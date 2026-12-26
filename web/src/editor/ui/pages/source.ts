import { type Editor, getNodeType } from "@tiptap/core";
import type { Node, Schema } from "@tiptap/pm/model";
import type { Command, EditorState } from "@tiptap/pm/state";
import { FileText } from "lucide-react";

import { parseId } from "@/api/boundary";
import type { PageId } from "@/api/types";
import { showToast } from "@/ui";

import { type FlatBlock, idOf, indexAt, readBlocks, subtreeEnd } from "../../flat/model";
import { asOneStep, canEdit, runAsStep } from "../steps";
import type { Asked, Entry, Source } from "../suggest/suggest";
import { type PageDirectory, type PageEntry, UNTITLED } from "./directory";

const toEntry = ({ id, title, icon, place }: PageEntry): Entry => ({
  id,
  label: title || UNTITLED,
  hint: place,
  group: "Pages",
  icon: icon ?? FileText,
  shortcut: null,
});

/** Puts a link to the page where the words were typed, as one step. */
function link(editor: Editor, asked: Asked, id: string): void {
  const pageId = parseId("PageId", id);
  if (pageId === null) return;
  asOneStep(editor, "pageLink", () => {
    editor
      .chain()
      .focus()
      .insertContentAt(asked, [
        { type: "pageLink", attrs: { pageId } },
        { type: "text", text: " " },
      ])
      .run();
  });
}

/** The menus behind "[[" and "@": the pages of the workspace, found by their titles. */
export const pageSources = (pages: PageDirectory): Source[] =>
  ["[[", "@"].map((sign) => ({
    name: `pages${sign}`,
    sign,
    label: "Pages",
    entries: (query) => pages.search(query).map(toEntry),
    pick: (id, asked, editor) => link(editor, asked, id),
  }));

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
    const below = blocks[subtreeEnd(blocks, block.index) - 1]?.end ?? block.end;
    const nodes = pageBlocks(state.schema, pageId, block.indent, !isEmpty);
    dispatch?.(state.tr.insert(isEmpty ? block.pos : below, nodes));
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
