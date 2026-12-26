import type { Node } from "@tiptap/pm/model";
import { type EditorState, NodeSelection, TextSelection, type Transaction } from "@tiptap/pm/state";

import { readBlocks } from "../../flat/model";

/** Where on the page what a transaction put there begins and ends, or `null` when it put nothing. */
function putBy(tr: Transaction): { from: number; to: number } | null {
  let from = Infinity;
  let to = -Infinity;
  tr.steps.forEach((step, index) => {
    const later = tr.mapping.slice(index + 1);
    step.getMap().forEach((_oldStart, _oldEnd, newStart, newEnd) => {
      if (newEnd === newStart) return;
      from = Math.min(from, later.map(newStart, -1));
      to = Math.max(to, later.map(newEnd, 1));
    });
  });
  return from < to ? { from, to } : null;
}

/** The place at the end of the text of the last block of text between the two places. */
function endOfLastText(doc: Node, from: number, to: number): number | null {
  let end: number | null = null;
  doc.nodesBetween(from, to, (node, pos) => {
    if (node.isTextblock && pos >= from && pos + node.nodeSize <= to) {
      end = pos + 1 + node.content.size;
    }
    return !node.isTextblock;
  });
  return end;
}

/** Whether the selection is where somebody goes on writing in what was pasted. */
function isInPasted({ selection }: EditorState, pasted: { from: number; to: number }): boolean {
  if (selection instanceof NodeSelection && selection.node.isBlock) return false;
  // The end of pasted words is the end of what was pasted, and the caret stands there.
  return selection.empty && selection.from >= pasted.from && selection.from <= pasted.to;
}

/**
 * After whole blocks were pasted the caret stands where writing goes on: at the end of the last
 * pasted text. ProseMirror leaves it behind what was pasted, which is the start of the block below,
 * or selects that block when it has no text, where the next letter does nothing. Pasted blocks
 * without any text have the caret in the text below them, and a line is made for it when they are
 * the last of the page. A paste into a line ends in that line, and is left alone.
 */
export function caretAfterPaste(
  transactions: readonly Transaction[],
  state: EditorState,
): Transaction | null {
  const paste = transactions.find((tr) => tr.getMeta("uiEvent") === "paste" && tr.docChanged);
  const pasted = paste ? putBy(paste) : null;
  if (!pasted || isInPasted(state, pasted)) return null;
  const { doc, tr } = state;
  const inText = endOfLastText(doc, pasted.from, pasted.to);
  if (inText !== null) return tr.setSelection(TextSelection.create(doc, inText));
  const below = readBlocks(doc).find((block) => block.pos >= pasted.to);
  if (below?.node.isTextblock) return tr.setSelection(TextSelection.create(doc, below.pos + 1));
  // Nothing to write in below: a line for it, at the depth of what stands there.
  const at = Math.min(pasted.to, doc.content.size);
  const above = readBlocks(doc).findLast((block) => block.end <= at);
  tr.insert(at, state.schema.node("textBlock", { indent: above?.indent ?? 0 }));
  return tr.setSelection(TextSelection.create(tr.doc, at + 1));
}
