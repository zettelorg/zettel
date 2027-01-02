import { getNodeType } from "@tiptap/core";
import type { Node, Schema } from "@tiptap/pm/model";
import { type Command, type Selection, TextSelection, type Transaction } from "@tiptap/pm/state";

import type { HeadingLevel, TextKind } from "../schema/kinds";
import { AS_HTML, MATH, MERMAID } from "../schema/codeBlock";
import { contentFor } from "../schema/content";
import {
  type FlatBlock,
  idOf,
  indexAt,
  isTextBlock,
  readBlocks,
  storedIndent,
  touchedRun,
} from "./model";

export type Target =
  | { kind: "heading"; level: HeadingLevel }
  | { kind: Exclude<TextKind, "heading"> }
  | { kind: CodeKind };

/** Code, and code that is shown as what it makes. */
type CodeKind = "code" | "html" | "mermaid" | "math";

const CODE: Record<CodeKind, Record<string, string>> = {
  code: {},
  html: { language: AS_HTML, view: AS_HTML },
  mermaid: { language: MERMAID },
  math: { language: MATH },
};

/** What a block of code is made with to be that kind, or `null` for a line of text. */
export const codeAttributes = ({ kind }: Target): Record<string, string> | null =>
  kind === "code" || kind === "html" || kind === "mermaid" || kind === "math" ? CODE[kind] : null;

/** Code is a node of its own, so the block is replaced by one with the same id. */
function converted(schema: Schema, node: Node, target: Target): Node {
  const attrs = { id: idOf(node), indent: storedIndent(node) };
  const code = codeAttributes(target);
  if (code) {
    const type = getNodeType("codeBlock", schema);
    return type.create({ ...attrs, ...code }, contentFor(type, node));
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

/** Changes one block, and tells whether its element was replaced. */
function change(tr: Transaction, { node, pos, end }: FlatBlock, target: Target): boolean {
  const isCode = codeAttributes(target) !== null;
  if (isTextBlock(node) && !isCode) {
    for (const [name, value] of Object.entries(target)) tr.setNodeAttribute(pos, name, value);
    return false;
  }
  if (!node.isTextblock || (node.type.spec.code && isCode)) return false;
  tr.replaceWith(pos, end, converted(tr.doc.type.schema, node, target));
  return true;
}

/** Changes every text and code block the selection touches. Others stay as they are. */
export function turnInto(target: Target): Command {
  return (state, dispatch) => {
    const { doc, selection, tr } = state;
    const { from, to } = touchedRun(state);
    // From the end, so that the positions of the blocks still to come hold.
    const blocks = readBlocks(doc).slice(from, to).toReversed();
    const replaced = blocks.filter((block) => change(tr, block, target));
    if (!tr.docChanged) return false;
    if (replaced.length > 0) restoreSelection(tr, doc, selection);
    dispatch?.(tr);
    return true;
  };
}
