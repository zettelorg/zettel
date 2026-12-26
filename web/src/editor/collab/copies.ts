import * as Y from "yjs";

import { addsNothing } from "./inlineContent";
import { liveBlockBefore } from "./lostContent";
import { blockId, blocksOf, copyId, insertBelow } from "./rescue";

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

/**
 * Two people who move a block, or turn it into code, leave two blocks with one id. A copy that adds
 * nothing to the oldest one is deleted. Every client picks the same, and deleting twice is harmless.
 *
 * One client may delete copy 1 because of copy 2 while another deletes copy 2 because of copy 3, and
 * somebody moves copy 3. So whoever deleted a copy keeps what was in it until the deletion is stored,
 * and puts it back when no copy is left. All that others stored before is known by then, and what they
 * do later they do knowing that this copy is gone.
 */
export class Copies {
  private readonly body: Y.XmlFragment;
  private yielded: Yielded[] = [];

  constructor(body: Y.XmlFragment) {
    this.body = body;
  }

  /** The deletions so far are stored. */
  forget(): void {
    this.yielded = [];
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
    const [keep, ...rest] = blocks.toSorted(compareAge);
    if (!keep) return;
    for (const copy of rest) {
      if (addsNothing(copy, keep)) {
        this.yielded.push({ id, content: copy.clone(), element: copy });
        this.body.delete(this.body.toArray().indexOf(copy), 1);
      } else {
        // The new id is derived, so every client writes the same value.
        copy.setAttribute("id", copyId(id, clockOf(copy)));
      }
    }
  }

  private restore(): void {
    const present = new Set(blocksOf(this.body).map(blockId));
    const gone = this.yielded.filter(({ id }) => !present.has(id));
    this.yielded = this.yielded.filter(({ id }) => present.has(id));
    for (const { content, element } of gone) {
      insertBelow(this.body, liveBlockBefore(element, this.body), content);
    }
  }
}
