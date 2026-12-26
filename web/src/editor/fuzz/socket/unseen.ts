import * as Y from "yjs";

import { bodyOf } from "../../collab/body";
import { setAttributes } from "../../collab/inlinePieces";
import { collectLostContent, type DeleteSet, type LostRun } from "../../collab/lostContent";
import { blockId, blocksOf, insertBelow, rescueId, toHeldText } from "../../collab/rescue";

/** Text somebody deleted without having seen it, as the server knows it. */
export interface Unseen {
  /** The block that is made for it. Never changes, whatever becomes of the text. */
  id: string;
  /** Who wrote it. */
  client: number;
  /** In reading order, one UTF-16 unit each. */
  units: { clock: number; unit: string }[];
  /** Page links among it. The server cannot put them back. */
  links: string;
  blockId: string | null;
  after: string | null;
  indent: number;
}

export const textOf = ({ units }: Unseen): string => units.map(({ unit }) => unit).join("");

function toUnseen(run: LostRun): Unseen {
  const { client, pieces, blockId: from, after, indent } = toHeldText(run);
  return {
    id: rescueId(run) ?? "",
    client: client ?? 0,
    units: pieces.flatMap(({ clock, piece }) =>
      piece.type === "text"
        ? piece.text.split("").map((unit, at) => ({ clock: clock + at, unit }))
        : [],
    ),
    links: JSON.stringify(pieces.filter(({ piece }) => piece.type === "node")),
    blockId: from,
    after,
    indent,
  };
}

export interface Outcome {
  /** What the update deleted that its author did not name. */
  unseen: Unseen[];
  deleted: DeleteSet;
}

export function applyWatching(doc: Y.Doc, update: Uint8Array): Outcome {
  const unseen: Unseen[] = [];
  let deleted = Y.createDeleteSet();
  const { ds: explicit } = Y.decodeUpdate(update);
  const look = (transaction: Y.Transaction) => {
    if (transaction.local) return;
    const loss = { transaction, explicit, fragment: bodyOf(doc), isOurs: () => true };
    deleted = transaction.deleteSet;
    unseen.push(...collectLostContent(loss).map(toUnseen));
  };
  doc.on("afterTransaction", look);
  Y.applyUpdate(doc, update);
  doc.off("afterTransaction", look);
  return { unseen, deleted };
}

/**
 * Writes the text into a plain block of its own: below the live copy of its block, else where that
 * was, else at the end of the page. Does nothing when a block of that name is there already.
 */
export function putBack(doc: Y.Doc, unseen: Unseen): void {
  const { id, blockId: from, after, indent } = unseen;
  const body = bodyOf(doc);
  const blocks = blocksOf(body);
  const named = (name: string | null) =>
    name === null ? undefined : blocks.find((block) => blockId(block) === name);
  if (named(id)) return;
  const above = named(from) ?? (after === null ? null : (named(after) ?? blocks.at(-1) ?? null));
  const block = new Y.XmlElement("textBlock");
  insertBelow(body, above, block);
  setAttributes(block, { id, kind: "paragraph", indent });
  const content = new Y.XmlText();
  block.insert(0, [content]);
  content.insert(0, textOf(unseen));
}
