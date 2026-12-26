import * as Y from "yjs";

import { bodyOf } from "../../collab/body";
import { setAttributes } from "../../collab/inlinePieces";
import { collectLostContent } from "../../collab/lostContent";
import { blockId, blocksOf, type HeldText, insertBelow, toHeldText } from "../../collab/rescue";

/** Text somebody deleted without having seen it, as the server knows it. */
export interface Unseen extends HeldText {
  id: string;
  /** Who wrote it. */
  client: number;
  text: string;
  /** Characters of page links in it, which the server leaves out. */
  leftOut: string;
}

/** Applies an update, and tells what it deleted that its author did not name. */
export function applyWatching(doc: Y.Doc, update: Uint8Array): Unseen[] {
  const unseen: Unseen[] = [];
  const { ds: explicit } = Y.decodeUpdate(update);
  const look = (transaction: Y.Transaction) => {
    if (transaction.local) return;
    const loss = { transaction, explicit, fragment: bodyOf(doc), isOurs: () => true };
    for (const run of collectLostContent(loss)) {
      const held = toHeldText(run);
      const id = held.rescueId ?? "";
      const text = held.pieces.map((piece) => (piece.type === "text" ? piece.text : "")).join("");
      const leftOut = JSON.stringify(held.pieces.filter(({ type }) => type === "node"));
      unseen.push({ ...held, id, client: Number(/\d+/.exec(id)?.[0]), text, leftOut });
    }
  };
  doc.on("afterTransaction", look);
  Y.applyUpdate(doc, update);
  doc.off("afterTransaction", look);
  return unseen;
}

/**
 * Writes the text into a plain block of its own: below the live copy of its block, else where that
 * was, else at the end of the page. Does nothing when a block of that name is there already.
 */
export function putBack(doc: Y.Doc, { id, text, blockId: from, after, indent }: Unseen): void {
  const body = bodyOf(doc);
  const blocks = blocksOf(body);
  const named = (name: string | null) =>
    name === null ? undefined : blocks.find((block) => blockId(block) === name);
  if (text === "" || named(id)) return;
  const above = named(from) ?? (after === null ? null : (named(after) ?? blocks.at(-1) ?? null));
  const block = new Y.XmlElement("textBlock");
  insertBelow(body, above, block);
  setAttributes(block, { id, kind: "paragraph", indent });
  const content = new Y.XmlText();
  block.insert(0, [content]);
  content.insert(0, text);
}
