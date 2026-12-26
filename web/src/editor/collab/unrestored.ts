import * as Y from "yjs";

import { inlineNodeIn, type InlinePiece, itemsOf, lastAttributes, textItems } from "./inlinePieces";
import { containerOf, type DeleteSet, lostFrom, type LostPiece, type LostRun } from "./lostContent";

/** What one undo reverts. */
export interface Undone {
  insertions: DeleteSet;
  deletions: DeleteSet;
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

/** Text or an inline node that is deleted, with the marks it had. */
interface Dead {
  item: Y.Item;
  piece: InlinePiece;
}

/** What a set names of the inline content of a block that is gone or was undone, in its order. */
function deadIn(container: Y.XmlElement, set: DeleteSet): Dead[] {
  const isDead = ({ id, deleted, redone }: Y.Item) =>
    deleted && redone === null && Y.isDeleted(set, id);
  const dead: Dead[] = [];
  for (const child of itemsOf(container)) {
    const node = inlineNodeIn(child);
    if (node && isDead(child)) {
      const attributes = lastAttributes(node);
      dead.push({ item: child, piece: { type: "node", name: node.nodeName, attributes } });
    }
    const type = child.content instanceof Y.ContentType ? child.content.type : null;
    if (!(type instanceof Y.XmlText)) continue;
    for (const { item, text, marks } of textItems(type, isDead)) {
      if (text !== null && isDead(item)) dead.push({ item, piece: { type: "text", text, marks } });
    }
  }
  return dead;
}

/** The blocks and cells whose content a set deletes from. */
function containersIn(transaction: Y.Transaction, set: DeleteSet): Set<Y.XmlElement> {
  const containers = new Set<Y.XmlElement>();
  Y.iterateDeletedStructs(transaction, set, (item) => {
    if (!(item instanceof Y.Item)) return;
    const container = item.content instanceof Y.ContentString || inlineNodeIn(item);
    const found = container ? containerOf(item) : null;
    if (found) containers.add(found);
  });
  return containers;
}

/** Whether there is nothing left to restore it into: its block is gone, or the text it was part of. */
const isOrphaned = ({ parent }: Y.Item, container: Y.XmlElement): boolean =>
  container._item?.deleted === true ||
  (parent instanceof Y.XmlText && parent._item?.deleted === true);

/**
 * Undoing a split deletes the second half and restores that text in the first. When somebody deleted
 * the first half meanwhile, or had it written again, only the deletion happens and the text is gone. This finds what the undo
 * removed that is a copy of something it could not put back.
 */
export function collectUnrestored(
  transaction: Y.Transaction,
  body: Y.XmlFragment,
  { insertions, deletions }: Undone,
  undoing: Y.Transaction,
): LostRun[] {
  // What had gone before is with the block it was in, or was put back from there.
  const isRemoved = ({ item }: Dead) => Y.isDeleted(undoing.deleteSet, item.id);
  const copies = [...containersIn(transaction, insertions)].flatMap((container) =>
    deadIn(container, insertions)
      .filter(isRemoved)
      .map(({ piece }) => piece),
  );
  return [...containersIn(transaction, deletions)].flatMap((container) => {
    const pieces = deadIn(container, deletions).flatMap(({ item, piece }): LostPiece[] => {
      // What this same edit had added is meant to go, and what lives on around it has been restored.
      if (Y.isDeleted(insertions, item.id) || !isOrphaned(item, container)) return [];
      const part = removedPart(piece, copies);
      return part ? [{ clock: item.id.clock, piece: part }] : [];
    });
    if (pieces.length === 0) return [];
    // What was around it is no longer known. It goes to the end of its block.
    const context = { before: [], after: [], offset: Infinity };
    return [lostFrom(container, body, { client: null, pieces, erased: [], context })];
  });
}
