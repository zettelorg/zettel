import * as Y from "yjs";

import { hasAllOf } from "./inlineContent";
import { type Attributes, lastAttributes, setAttributes } from "./inlinePieces";
import { liveBlockBefore } from "./lostContent";
import {
  blockId,
  blocksOf,
  copyId,
  insertBelow,
  originalId,
  removeBlock,
  rescuedBy,
} from "./blocks";
import { isAlive, spansIn } from "./changes";
import { type Lineage, rootsOf } from "./lineage";
import { SpanSet } from "./spans";
import { Unstored } from "./unstored";

/** A copy this client deleted because another one had everything it held. */
interface Yielded {
  id: string;
  /** What it held, not part of the document. */
  content: Y.XmlElement;
  /** The deleted element, for its place. */
  element: Y.XmlElement;
}

const clockOf = (element: Y.XmlElement): Y.ID => element._item?.id ?? Y.createID(0, 0);

function compareAge(a: Y.XmlElement, b: Y.XmlElement): number {
  const [x, y] = [clockOf(a), clockOf(b)];
  return x.client - y.client || x.clock - y.clock;
}

/** Attributes that somebody wrote or chose, where the others are how a block looks. */
const CONTENT = ["alt", "name", "fileId", "pageId"];
/** What a merge says about these two is as good as anything. */
const PLACE = ["id", "indent"];
const DEFAULTS: Record<string, unknown> = { kind: "paragraph" };

/** What the copy says where the other block says nothing. */
function news(copy: Y.XmlElement, keep: Y.XmlElement): Attributes {
  const own = lastAttributes(keep);
  return Object.fromEntries(
    Object.entries(lastAttributes(copy)).filter(([name]) => {
      const isSilent = own[name] === undefined || own[name] === DEFAULTS[name];
      return isSilent && !PLACE.includes(name);
    }),
  );
}

/** Whether all that is in the copy is in the other block, or can be written there. */
export function addsNothing(copy: Y.XmlElement, keep: Y.XmlElement): boolean {
  const [own, others] = [lastAttributes(keep), lastAttributes(copy)];
  const isTorn = CONTENT.some(
    (name) => own[name] !== undefined && others[name] !== undefined && own[name] !== others[name],
  );
  return !isTorn && hasAllOf(keep, copy);
}

/**
 * Whether there is something in the copy that was typed or put there since, by where each letter comes
 * from: the same letters can be in the other block by chance. When nothing that ever was in both is known
 * to be the same, the page has not seen how the copies came about, and then this says nothing.
 */
function hasOwnText(copy: Y.XmlElement, keep: Y.XmlElement, lineage: Lineage): boolean {
  const roots = (block: Y.XmlElement, counts: (item: Y.Item) => boolean) =>
    rootsOf(lineage, spansIn(block, counts));
  const anything = () => true;
  const ever = new SpanSet(roots(keep, anything));
  if (!roots(copy, anything).some((root) => ever.has(root))) return false;
  const kept = new SpanSet(roots(keep, isAlive));
  return roots(copy, isAlive).some((root) => !kept.covers(root));
}

/**
 * Two people who move a block, or turn it into code, leave two blocks with one id. One stays: the
 * oldest, or of blocks made for lost text the one its author made. A copy that adds nothing to it is
 * deleted, and what only the copy says about the block, such as that it is done, is written into the
 * one that stays. Every client does the same, and doing it twice is harmless.
 *
 * One client may delete copy 1 because of copy 2 while another deletes copy 2 because of copy 3, and
 * somebody moves copy 3. So whoever deleted a copy keeps what was in it until the deletion is stored,
 * and puts it back when no copy is left. All that others stored before is known by then, and what they
 * do later they do knowing that this copy is gone.
 */
export class Copies {
  private readonly body: Y.XmlFragment;
  private readonly lineage: Lineage;
  private readonly yielded: Unstored<Yielded>;

  constructor(body: Y.XmlFragment, lineage: Lineage, changes: () => number) {
    this.body = body;
    this.lineage = lineage;
    this.yielded = new Unstored(changes);
  }

  /** So many changes are stored. */
  forget(stored: number): void {
    this.yielded.forget(stored);
  }

  /** Somebody has taken these blocks away, by the names they were made with. */
  drop(names: ReadonlySet<string>): void {
    this.yielded.keep(({ id }) => !names.has(originalId(id)));
  }

  /** Leaves one block for each id, and at least one for each id that had several. */
  resolve(): void {
    this.restore();
    const copies = new Map<string, Y.XmlElement[]>();
    for (const block of blocksOf(this.body)) {
      const id = blockId(block);
      if (id !== null) copies.set(id, [...(copies.get(id) ?? []), block]);
    }
    for (const [id, blocks] of copies) if (blocks.length > 1) this.resolveOne(id, blocks);
  }

  private resolveOne(id: string, blocks: Y.XmlElement[]): void {
    // The page of whoever wrote the text knows best. The server may yet take something out of its own.
    const author = rescuedBy(id)?.client;
    const isForeign = (block: Y.XmlElement) => Number(clockOf(block).client !== author);
    const [keep, ...rest] = blocks.toSorted(
      (a, b) => isForeign(a) - isForeign(b) || compareAge(a, b),
    );
    if (!keep) return;
    for (const copy of rest) {
      if (addsNothing(copy, keep) && !hasOwnText(copy, keep, this.lineage)) {
        setAttributes(keep, news(copy, keep));
        this.yielded.add({ id, content: copy.clone(), element: copy });
        removeBlock(copy);
      } else {
        // The new id is derived, so every client writes the same value.
        copy.setAttribute("id", copyId(id, clockOf(copy)));
      }
    }
  }

  private restore(): void {
    const present = new Set(blocksOf(this.body).map(blockId));
    const gone = this.yielded.items.filter(({ id }) => !present.has(id));
    this.yielded.keep(({ id }) => present.has(id));
    for (const { content, element } of gone) {
      insertBelow(this.body, liveBlockBefore(element, this.body), content);
    }
  }
}
