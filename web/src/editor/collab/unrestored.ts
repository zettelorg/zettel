import * as Y from "yjs";

import { inlineNodeIn, type InlinePiece, lastAttributes } from "./inlinePieces";
import { containerOf, type DeleteSet, lostFrom, type LostRun } from "./lostContent";

/** What one undo reverts. */
export interface Undone {
  insertions: DeleteSet;
  deletions: DeleteSet;
}

/** Text, or an inline node, that is deleted now. */
interface Dead {
  item: Y.Item;
  piece: InlinePiece;
}

function pieceIn(item: Y.Item): InlinePiece | null {
  if (item.content instanceof Y.ContentString) {
    return { type: "text", text: item.content.str, marks: {} };
  }
  const node = inlineNodeIn(item);
  return node && { type: "node", name: node.nodeName, attributes: lastAttributes(node) };
}

function deadIn(transaction: Y.Transaction, set: DeleteSet): Dead[] {
  const dead: Dead[] = [];
  Y.iterateDeletedStructs(transaction, set, (item) => {
    if (!(item instanceof Y.Item) || !item.deleted || item.redone !== null) return;
    const piece = pieceIn(item);
    if (piece) dead.push({ item, piece });
  });
  return dead;
}

const textOf = (piece: InlinePiece): string => (piece.type === "text" ? piece.text : "");

/** What of `piece` is among the copies that went away. Either may be in more parts than the other. */
function removedPart(piece: InlinePiece, copies: readonly InlinePiece[]): InlinePiece | null {
  if (piece.type === "node") {
    const own = JSON.stringify(piece);
    return copies.some((copy) => JSON.stringify(copy) === own) ? piece : null;
  }
  const texts = copies.map(textOf);
  if (texts.join("").includes(piece.text)) return piece;
  const text = texts.filter((copy) => piece.text.includes(copy)).join("");
  return text === "" ? null : { ...piece, text };
}

/**
 * Undoing a split deletes the second half and restores that text in the first. When somebody deleted
 * the first half meanwhile, only the deletion happens and the text is gone. This finds what the undo
 * removed that is a copy of something it could not put back.
 */
export function collectUnrestored(
  transaction: Y.Transaction,
  body: Y.XmlFragment,
  { insertions, deletions }: Undone,
): LostRun[] {
  const copies = deadIn(transaction, insertions).map(({ piece }) => piece);
  const lost = new Map<Y.XmlElement, InlinePiece[]>();
  for (const { item, piece } of deadIn(transaction, deletions)) {
    const container = containerOf(item);
    const part = container?._item?.deleted ? removedPart(piece, copies) : null;
    if (container && part) lost.set(container, [...(lost.get(container) ?? []), part]);
  }
  return Array.from(lost, ([container, pieces]) =>
    lostFrom(container, body, { offset: Infinity, pieces, rescueId: null }),
  );
}
