/**
 * Puts the block of a page that was just made into the text. It is a file of its own, which is fetched when somebody asks for
 * such a page: nobody waits for it at a key, because the page has to be made first.
 */
// The editor is loaded before it: see `handle/handleParts.ts`.
import "../../editor";

import { getNodeType } from "@tiptap/core";
import type { Node, Schema } from "@tiptap/pm/model";
import type { Command } from "@tiptap/pm/state";

import type { PageId } from "@/api/types";

import { idOf, readBlocks } from "../../flat/model";
import { belowFamily } from "../steps";

/** As what a page is shown in the text. */
type Shown = "pageBlock" | "databaseBlock";

/** The block of a page, and a line below it to go on writing in where there would be none. */
const pageBlocks = (
  schema: Schema,
  [as, pageId]: readonly [Shown, PageId],
  indent: number,
  withLine: boolean,
): Node[] => [
  getNodeType(as, schema).create({ pageId, indent }),
  ...(withLine ? [getNodeType("textBlock", schema).create({ indent })] : []),
];

/**
 * Puts the block of a page beside the block with that id, wherever that is by now: above an empty
 * line, below anything else and what is under it, and at the end of the page when the block is
 * gone. It is put there by position. The caret and what is selected stay where the person has them
 * by then, and the page is not scrolled.
 */
export const putBeside =
  (id: string | null, pageId: PageId, as: Shown = "pageBlock"): Command =>
  (state, dispatch) => {
    const blocks = readBlocks(state.doc);
    const block = blocks.find(({ node }) => id !== null && idOf(node) === id);
    if (!block) {
      const end = state.doc.content.size;
      dispatch?.(state.tr.insert(end, pageBlocks(state.schema, [as, pageId], 0, false)));
      return true;
    }
    const isEmpty = block.node.isTextblock && block.node.content.size === 0;
    const nodes = pageBlocks(state.schema, [as, pageId], block.indent, !isEmpty);
    dispatch?.(state.tr.insert(isEmpty ? block.pos : belowFamily(blocks, block), nodes));
    return true;
  };
