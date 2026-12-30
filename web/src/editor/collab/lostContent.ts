import * as Y from "yjs";

import type { BlockId } from "@/api/types";

import { readId } from "../schema/ids";
import { type Beside, nowhere, type Torn } from "./beside";
import { elementIn } from "./blocks";
import { type Context, contextAt } from "./context";
import {
  inlineNodeIn,
  type InlinePiece,
  itemsOf,
  lastAttribute,
  lastAttributes,
  nodeUnit,
  textItems,
} from "./inlinePieces";

/** Yjs does not export this type by name. */
export type DeleteSet = Y.Transaction["deleteSet"];

/** The part of a shared type that tells where it sits. Deleted types have it too. */
interface Placed {
  _item: Y.Item | null;
}

/** Lost text that was typed in one go, or a lost inline node, with the Yjs clock it begins at. */
export interface LostPiece {
  clock: number;
  piece: InlinePiece;
}

/** Text that a change deleted without its author having seen it. Holds in any copy of the page. */
export interface LostText {
  /**
   * The Yjs client it was typed under. The server knows it by that name and may put it back as well.
   * `null` when only this browser knows that it is lost.
   */
  client: number | null;
  pieces: LostPiece[];
  /** What this client had deleted itself at the same place before: a clock and a length each. */
  erased: [number, number][];
  /** The block it was in. A copy of that block has the same id. */
  blockId: BlockId | null;
  indent: number;
  /** Where it was in what that author did see. */
  context: Context;
}

/** The same in the document where it was lost. */
export interface LostRun extends LostText {
  /** The block or cell it was in, dead or alive. */
  container: Y.XmlElement | null;
  /** The block to put a new one after. `null` is the start of the page. */
  above: () => Y.XmlElement | null;
  /** Whose clocks the pieces have. `null` when the text is from another document. */
  writer: number | null;
  /** The letters that its deleter saw around it. */
  beside: Beside;
  torn: Torn;
}

const parentOf = (type: Placed): Y.Item["parent"] => type._item?.parent ?? null;

/**
 * Live block just before the place where `element` is or was. `null` means the start of the page.
 * `restored` has the live blocks that were written for dead ones, by the items of these.
 */
export function liveBlockBefore(
  element: Y.XmlElement,
  fragment: Y.XmlFragment,
  restored: ReadonlyMap<Y.Item | null, Y.XmlElement> = new Map(),
): Y.XmlElement | null {
  let block: Placed = element;
  for (;;) {
    const parent = parentOf(block);
    if (parent === fragment) break;
    if (!(parent instanceof Y.AbstractType)) return null;
    block = parent;
  }
  let item = block._item;
  while (item?.deleted && !restored.has(item)) item = item.left;
  return restored.get(item) ?? (item && elementIn(item));
}

/** What is known of it before its place is. */
type Loose = Omit<LostText, "blockId" | "indent"> & Partial<Pick<LostRun, "beside" | "torn">>;

export function lostFrom(container: Y.XmlElement, fragment: Y.XmlFragment, text: Loose): LostRun {
  const indent = lastAttribute(container, "indent");
  return {
    beside: nowhere,
    torn: { letters: 0, isAll: false },
    ...text,
    blockId: readId(lastAttribute(container, "id")),
    indent: typeof indent === "number" ? indent : 0,
    container,
    above: () => liveBlockBefore(container, fragment),
    writer: text.client,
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
  /** Whether this letter is alive, and stays behind where all around it has gone. It counts as lost. */
  isStranded?: (id: Y.ID) => boolean;
}

/** `seen`: whoever deleted the block knew it. `gone`: it has nothing to do with this change. */
type Fate = "seen" | "lost" | "gone";

function fateOf(loss: Loss, item: Y.Item, id: Y.ID): Fate {
  const { transaction, explicit, isOurs } = loss;
  if (!item.deleted) {
    if (loss.isStranded?.(id) === true) return "lost";
    // What this same change inserted is the copy of something that is counted already.
    return id.clock < (transaction.beforeState.get(id.client) ?? 0) ? "seen" : "gone";
  }
  if (!Y.isDeleted(transaction.deleteSet, id)) return "gone";
  if (Y.isDeleted(explicit, id)) return "seen";
  return isOurs(id.client) ? "lost" : "gone";
}

/** So many letters on each side say where a text belongs. */
export const BESIDE = 32;

/** Collects the lost content of one block in runs, each at the offset its deleter would give it. */
class Runs {
  private readonly runs: (Omit<Loose, "context"> & { offset: number })[] = [];
  /** What the deleter saw, and by whom and when it was written. */
  private readonly seen: string[] = [];
  private readonly seenIds: Y.ID[] = [];
  /** Where in that something stays. */
  private readonly kept: number[] = [];
  /** The run that is open. A run has one author, and ends at what the deleter saw. */
  private open: (typeof this.runs)[number] | null = null;
  /** What its author had deleted at this place, before a run was open. */
  private erased: [number, number][] = [];

  /** `isThere`: whether the deleter has left it there. */
  add(fate: Fate, { client, clock }: Y.ID, piece: InlinePiece, isThere: boolean): void {
    if (fate === "gone") return;
    if (fate === "seen") {
      this.seen.push(piece.type === "text" ? piece.text : nodeUnit(piece.name, piece.attributes));
      if (isThere) this.kept.push(this.seenIds.length);
      this.seenIds.push(Y.createID(client, clock));
      this.open = null;
      this.erased = [];
      return;
    }
    if (this.open?.client !== client) {
      this.open = { client, pieces: [], erased: this.erased, offset: this.seen.length };
      this.runs.push(this.open);
      this.erased = [];
    }
    const last = this.open.pieces.at(-1);
    if (last && continues(last, clock, piece)) last.piece = joined(last.piece, piece);
    else this.open.pieces.push({ clock, piece });
  }

  finish(): Loose[] {
    return this.runs.map(({ offset, ...run }) => ({
      ...run,
      context: contextAt(this.seen, offset),
      beside: {
        before: this.seenIds.slice(Math.max(offset - BESIDE, 0), offset).toReversed(),
        after: this.seenIds.slice(offset, offset + BESIDE),
      },
      torn: {
        letters:
          (this.kept.find((at) => at >= offset) ?? this.seen.length) -
          (this.kept.findLast((at) => at < offset) ?? -1) -
          1,
        isAll: this.kept.length === 0,
      },
    }));
  }

  /** The author deleted this earlier. The server may not know that yet. */
  skip({ clock }: Y.ID, length: number): void {
    (this.open?.erased ?? this.erased).push([clock, length]);
  }
}

const continues = ({ clock, piece }: LostPiece, next: number, other: InlinePiece): boolean =>
  piece.type === "text" &&
  other.type === "text" &&
  piece.marks === other.marks &&
  clock + piece.text.length === next;

const joined = (piece: InlinePiece, more: InlinePiece): InlinePiece =>
  piece.type === "text" && more.type === "text"
    ? { ...piece, text: piece.text + more.text }
    : piece;

/** Reads the text of one `Y.XmlText`, dead or alive. */
function readText(loss: Loss, text: Y.XmlText, runs: Runs): void {
  const { transaction } = loss;
  // The marks its author saw. A format can be somebody else's, whatever became of it now.
  const counts = ({ id, deleted }: Y.Item) =>
    id.clock < (transaction.beforeState.get(id.client) ?? 0) &&
    (!deleted || Y.isDeleted(transaction.deleteSet, id));
  for (const { item, text: units, marks } of textItems(text, counts)) {
    if (units === null) {
      if (loss.isOurs(item.id.client)) runs.skip(item.id, item.length);
      continue;
    }
    for (const [at, unit] of units.split("").entries()) {
      const id = Y.createID(item.id.client, item.id.clock + at);
      const fate = fateOf(loss, item, id);
      const wasErased = fate === "gone" && item.deleted && loss.isOurs(id.client);
      if (wasErased) runs.skip(id, 1);
      else runs.add(fate, id, { type: "text", text: unit, marks }, !item.deleted);
    }
  }
}

function readContainer(loss: Loss, container: Y.XmlElement): Loose[] {
  const runs = new Runs();
  for (const child of itemsOf(container)) {
    const type = child.content instanceof Y.ContentType ? child.content.type : null;
    if (type instanceof Y.XmlText) readText(loss, type, runs);
    const node = inlineNodeIn(child);
    if (!node) continue;
    const piece = { type: "node" as const, name: node.nodeName, attributes: lastAttributes(node) };
    runs.add(fateOf(loss, child, child.id), child.id, piece, !child.deleted);
  }
  return runs.finish();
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
  return [...containers].flatMap((container) => lostIn(loss, container, fragment));
}

/** What is lost of one block or cell. */
export const lostIn = (loss: Loss, container: Y.XmlElement, fragment: Y.XmlFragment): LostRun[] =>
  readContainer(loss, container).map((run) => lostFrom(container, fragment, run));
