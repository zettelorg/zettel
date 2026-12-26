import type { Editor } from "@tiptap/core";
import { FileText } from "lucide-react";

import { parseId } from "@/api/boundary";
import { showToast } from "@/ui";

import { idOf, readBlocks } from "../../flat/model";
import { caretBlock, insertLeaf } from "../slash/insert";
import { asOneStep } from "../steps";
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
  asOneStep(editor, () => {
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

/** Opens the menu of pages at the caret, as if "[[" had been typed. */
export const askForPage = (editor: Editor): void => {
  editor.chain().focus().insertContent("[[").run();
};

/** Where the block with that id is now, with the caret put into it, if it is still there. */
function backTo(editor: Editor, id: string | null): boolean {
  const block = readBlocks(editor.state.doc).find(({ node }) => id !== null && idOf(node) === id);
  if (!block?.node.isTextblock) return false;
  return editor.commands.setTextSelection(block.pos + 1);
}

/**
 * "Sub-page": the page is made first, and its block only when there is a page to show. The block goes
 * beside the one that had the caret when it was asked for, wherever that is by then.
 */
export async function addSubpage(editor: Editor, pages: PageDirectory): Promise<void> {
  const asked = caretBlock(editor.state);
  const from = asked ? idOf(asked.node) : null;
  try {
    const pageId = await pages.createSubpage();
    if (editor.isDestroyed) return;
    asOneStep(editor, () => {
      backTo(editor, from);
      editor.commands.command(({ state, dispatch }) =>
        insertLeaf("pageBlock", { pageId })(state, dispatch),
      );
    });
  } catch {
    showToast({ title: "The page could not be made", tone: "danger" });
  }
}
