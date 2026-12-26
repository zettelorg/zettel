import type * as Y from "yjs";

import { elementIn } from "./blocks";
import { addedBlocks, deletedItems, hasChanged, isAlive, spansIn, wasThereBefore } from "./changes";
import { everythingIn, inCode, lastAttributes, nameOf, nodeUnit } from "./inlinePieces";
import type { Lineage } from "./lineage";
import { type Span, SpanSet } from "./spans";

/** A unit of text, or an inline node, as itself or as a part of the address that stands for it. */
interface Unit {
  text: string;
  span: Span;
}

/** What a block says, without the dead characters that were not in `said`. */
function unitsOf(block: Y.XmlElement, isCode: boolean, said: SpanSet): Unit[] {
  const units = [...everythingIn(block)].flatMap(({ item, ...written }): Unit[] => {
    const { client, clock } = item.id;
    if (written.node === null) {
      const units = written.text.split("");
      return units.map((text, at) => ({ text, span: { client, clock: clock + at, len: 1 } }));
    }
    const unit = nodeUnit(written.node.nodeName, lastAttributes(written.node));
    const parts = isCode ? inCode([unit]) : [unit];
    return parts.map((text) => ({ text, span: { client, clock, len: 1 } }));
  });
  return units.filter(({ span }) => said.has(span));
}

/** What both begin with, and what both end with behind that. */
function inBoth(old: readonly Unit[], now: readonly Unit[]): [Unit, Unit][] {
  const pairs: [Unit, Unit][] = [];
  const most = Math.min(old.length, now.length);
  const add = (one: Unit | undefined, other: Unit | undefined): boolean => {
    if (one === undefined || other === undefined) return false;
    if (one.text === other.text) pairs.push([one, other]);
    return one.text === other.text;
  };
  let start = 0;
  while (start < most && add(old[start], now[start])) start++;
  let end = 1;
  while (end <= most - start && add(old.at(-end), now.at(-end))) end++;
  return pairs;
}

/** A block that is gone, and what was in it at the end. */
interface Gone {
  block: Y.XmlElement;
  said: SpanSet;
}

/**
 * Finds out which blocks of others are copies of ones that were there. Whoever moves a block, turns it
 * into code or brings it back writes a new one with its name. The update does not say which character
 * is which, but both have the same text, apart from what else was done to it at the same time.
 */
export class Received {
  private readonly body: Y.XmlFragment;
  private readonly lineage: Lineage;
  /** By name, and in the order in which they went. */
  private readonly gone = new Map<string, Gone[]>();

  constructor(body: Y.XmlFragment, lineage: Lineage) {
    this.body = body;
    this.lineage = lineage;
  }

  /** Must be called in `afterTransaction` for every change, before anybody repairs it. */
  observe(transaction: Y.Transaction): void {
    if (!hasChanged(transaction, this.body)) return;
    for (const item of deletedItems(transaction, transaction.deleteSet)) {
      const block = item.parent === this.body ? elementIn(item) : null;
      const name = block && nameOf(block);
      if (!block || name === null) continue;
      const said = new SpanSet(spansIn(block, (one) => wasThereBefore(transaction, one)));
      this.gone.set(name, [...(this.gone.get(name) ?? []), { block, said }]);
    }
    if (transaction.local) return;
    for (const block of addedBlocks(transaction, this.body)) this.learn(block);
  }

  private learn(copy: Y.XmlElement): void {
    const now = new SpanSet(spansIn(copy, isAlive));
    for (const { block, said } of (this.gone.get(nameOf(copy) ?? "") ?? []).toReversed()) {
      const isCode = block.nodeName === "codeBlock" || copy.nodeName === "codeBlock";
      const pairs = inBoth(unitsOf(block, isCode, said), unitsOf(copy, isCode, now));
      for (const [from, to] of pairs) this.lineage.learn(from.span, to.span);
    }
  }
}
