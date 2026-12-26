import { getNodeType } from "@tiptap/core";
import type { Node, Schema } from "@tiptap/pm/model";
import { type Command, type Selection, TextSelection, type Transaction } from "@tiptap/pm/state";

import type { HeadingLevel, TextKind } from "../schema/kinds";
import { contentFor } from "./content";
import { idOf, indexAt, isTextBlock, readBlocks, storedIndent, touchedRun } from "./model";

export type Target =
  | { kind: "heading"; level: HeadingLevel }
  | { kind: Exclude<TextKind, "heading"> }
  | { kind: "code" };

/** Code is a node of its own, so the block is replaced by one with the same id. */
function converted(schema: Schema, node: Node, target: Target): Node {
  const attrs = { id: idOf(node), indent: storedIndent(node) };
  if (target.kind === "code") {
    const type = getNodeType("codeBlock", schema);
    return type.create(attrs, contentFor(type, node));
  }
  const type = getNodeType("textBlock", schema);
  return type.create({ ...attrs, ...target }, contentFor(type, node));
}

/** Where a selection is, in terms that survive the replacement of its blocks. */
interface Place {
  index: number;
  offset: number;
}

const placeOf = (doc: Node, pos: number): Place => {
  const $pos = doc.resolve(pos);
  return { index: indexAt(doc, pos), offset: $pos.depth === 1 ? $pos.parentOffset : 0 };
};

function restoreSelection(tr: Transaction, doc: Node, { anchor, head }: Selection): void {
  const blocks = readBlocks(tr.doc);
  const [from, to] = [anchor, head].map((pos) => {
    const { index, offset } = placeOf(doc, pos);
    const block = blocks[index];
    return block ? block.pos + 1 + Math.min(offset, block.node.content.size) : 0;
  });
  if (from === undefined || to === undefined) return;
  tr.setSelection(TextSelection.between(tr.doc.resolve(from), tr.doc.resolve(to)));
}

/** Changes every text and code block the selection touches. Others stay as they are. */
export function turnInto(target: Target): Command {
  return (state, dispatch) => {
    const { doc, schema, selection, tr } = state;
    const { from, to } = touchedRun(state);
    let isReplaced = false;
    // From the end, so that the positions of the blocks still to come hold.
    for (const { node, pos, end } of readBlocks(doc).slice(from, to).toReversed()) {
      if (isTextBlock(node) && target.kind !== "code") {
        for (const [name, value] of Object.entries(target)) tr.setNodeAttribute(pos, name, value);
      } else if (node.isTextblock && (isTextBlock(node) || target.kind !== "code")) {
        tr.replaceWith(pos, end, converted(schema, node, target));
        isReplaced = true;
      }
    }
    if (!tr.docChanged) return false;
    if (isReplaced) restoreSelection(tr, doc, selection);
    dispatch?.(tr);
    return true;
  };
}
