import * as Y from "yjs";

import {
  inlineNodeIn,
  type InlinePiece,
  itemsOf,
  lastAttribute,
  lastAttributes,
  textItems,
} from "./inlinePieces";

/** Yjs does not export this type by name. */
export type DeleteSet = Y.Transaction["deleteSet"];

/** The part of a shared type that tells where it sits. Deleted types have it too. */
interface Placed {
  _item: Y.Item | null;
}

/** Text that a change deleted without its author having seen it. Holds in any copy of the page. */
export interface LostText {
  /**
   * The id of the block that is made for it if it has nowhere else to go. It comes from the first
   * character, so whoever puts the text back, this browser or the server, makes the same block. `null`
   * lets the block have any id.
   */
  rescueId: string | null;
  /** The block it was in. A copy of that block has the same id. */
  blockId: string | null;
  indent: number;
  /** Inline units before it which that author did see. */
  offset: number;
  pieces: InlinePiece[];
}

/** The same in the document where it was lost. */
export interface LostRun extends LostText {
  /** The block or cell it was in, dead or alive. */
  container: Y.XmlElement | null;
  /** The block to put a new one after. `null` is the start of the page. */
  above: () => Y.XmlElement | null;
}

const parentOf = (type: Placed): Y.Item["parent"] => type._item?.parent ?? null;

/** Live block just before the place where `element` is or was. `null` means the start of the page. */
export function liveBlockBefore(
  element: Y.XmlElement,
  fragment: Y.XmlFragment,
): Y.XmlElement | null {
  let block: Placed = element;
  for (;;) {
    const parent = parentOf(block);
    if (parent === fragment) break;
    if (!(parent instanceof Y.AbstractType)) return null;
    block = parent;
  }
  let item = block._item;
  while (item?.deleted) item = item.left;
  const type = item?.content instanceof Y.ContentType ? item.content.type : null;
  return type instanceof Y.XmlElement ? type : null;
}

/** What is known of it before its place is. */
type Loose = Pick<LostText, "rescueId" | "offset" | "pieces">;

export function lostFrom(container: Y.XmlElement, fragment: Y.XmlFragment, text: Loose): LostRun {
  const id = lastAttribute(container, "id");
  const indent = lastAttribute(container, "indent");
  return {
    ...text,
    blockId: typeof id === "string" ? id : null,
    indent: typeof indent === "number" ? indent : 0,
    container,
    above: () => liveBlockBefore(container, fragment),
  };
}

/** The element whose children are inline content: a text block, a code block or a table cell. */
export function containerOf(item: Y.Item): Y.XmlElement | null {
  const { parent } = item;
  const element = parent instanceof Y.XmlText ? parent.parent : parent;
  return element instanceof Y.XmlElement ? element : null;
}

/** Text, or an inline node. */
const isInlineContent = (item: Y.Item): boolean =>
  item.content instanceof Y.ContentString
    ? item.parent instanceof Y.XmlText
    : item.parentSub === null && inlineNodeIn(item) !== null;

export interface Loss {
  transaction: Y.Transaction;
  fragment: Y.XmlFragment;
  /** The ids that the authors of the change deleted on purpose, taken from the updates themselves. */
  explicit: DeleteSet;
  /** Whether what the client with this id wrote is to be rescued here. */
  isOurs: (client: number) => boolean;
}

/** `seen`: whoever deleted the block knew it. `gone`: it has nothing to do with this change. */
type Fate = "seen" | "lost" | "gone";

function fateOf({ transaction, explicit, isOurs }: Loss, item: Y.Item, id: Y.ID): Fate {
  if (!item.deleted) {
    // What this same change inserted is the copy of something that is counted already.
    return id.clock < (transaction.beforeState.get(id.client) ?? 0) ? "seen" : "gone";
  }
  if (!Y.isDeleted(transaction.deleteSet, id)) return "gone";
  if (Y.isDeleted(explicit, id)) return "seen";
  return isOurs(id.client) ? "lost" : "gone";
}

/** Collects the lost content of one block in runs, each at the offset its deleter would give it. */
class Runs {
  readonly runs: Loose[] = [];
  private offset = 0;
  /** Who wrote the run that is open. A run has one author, and is named after the first character. */
  private author: number | null = null;

  add(fate: Fate, { client, clock }: Y.ID, piece: InlinePiece): void {
    if (fate === "gone") return;
    if (fate === "seen") {
      this.offset += 1;
      this.author = null;
      return;
    }
    if (this.author !== client) {
      this.runs.push({ rescueId: `r${client}-${clock}`, offset: this.offset, pieces: [] });
    }
    this.author = client;
    const pieces = this.runs.at(-1)?.pieces ?? [];
    const last = pieces.at(-1);
    if (piece.type === "text" && last?.type === "text" && last.marks === piece.marks) {
      last.text += piece.text;
    } else pieces.push(piece);
  }
}

function readContainer(loss: Loss, container: Y.XmlElement): Loose[] {
  const runs = new Runs();
  const counts = (format: Y.Item) => fateOf(loss, format, format.id) !== "gone";
  for (const child of itemsOf(container)) {
    const node = inlineNodeIn(child);
    if (node) {
      const attributes = lastAttributes(node);
      runs.add(fateOf(loss, child, child.id), child.id, {
        type: "node",
        name: node.nodeName,
        attributes,
      });
    }
    const type = child.content instanceof Y.ContentType ? child.content.type : null;
    if (!(type instanceof Y.XmlText)) continue;
    for (const { item, text, marks } of textItems(type, counts)) {
      for (const [at, unit] of text.split("").entries()) {
        const id = Y.createID(item.id.client, item.id.clock + at);
        runs.add(fateOf(loss, item, id), id, { type: "text", text: unit, marks });
      }
    }
  }
  return runs.runs;
}

/**
 * Must run in `afterTransaction`: the deletions are applied, but the content is still in memory
 * because garbage collection comes later.
 */
export function collectLostContent(loss: Loss): LostRun[] {
  const { transaction, fragment, isOurs } = loss;
  const containers = new Set<Y.XmlElement>();
  Y.iterateDeletedStructs(transaction, transaction.deleteSet, (struct) => {
    if (!(struct instanceof Y.Item) || !isOurs(struct.id.client)) return;
    if (!isInlineContent(struct)) return;
    const container = containerOf(struct);
    if (container) containers.add(container);
  });
  return [...containers].flatMap((container) =>
    readContainer(loss, container).map((run) => lostFrom(container, fragment, run)),
  );
}
