import type { Node, Slice } from "@tiptap/pm/model";
import type { Transaction } from "@tiptap/pm/state";
import { ReplaceStep, type Step } from "@tiptap/pm/transform";

import { inlineNodeAsText } from "../schema/inline";
import { firstNot } from "./spans";

/** A part of a page that was on it before: where it is, and where it was. */
export interface Stretch {
  at: number;
  len: number;
  from: number;
}

/** Text or an inline node, with its position. */
interface Leaf {
  node: Node;
  pos: number;
}

/** All the inline content of a node that begins at `pos`. */
export function leavesOf(node: Node, pos: number): Leaf[] {
  if (node.isInline) return [{ node, pos }];
  const leaves: Leaf[] = [];
  node.descendants((child, offset) => {
    if (child.isInline) leaves.push({ node: child, pos: pos + 1 + offset });
  });
  return leaves;
}

/** What it says in code, which is the same whatever kind of block it is in. */
const asCode = ({ node }: Leaf): string =>
  node.text ?? inlineNodeAsText(node.type.name, node.attrs);

const textOf = (node: Node): string => leavesOf(node, 0).map(asCode).join("");

/** The parts of the stretches that are within a range. */
function within(stretches: readonly Stretch[], at: number, len: number): Stretch[] {
  const parts: Stretch[] = [];
  const first = firstNot(stretches, (one) => one.at + one.len <= at);
  for (let index = first; index < stretches.length; index++) {
    const one = stretches[index];
    if (!one || one.at >= at + len) break;
    const start = Math.max(one.at, at);
    const end = Math.min(one.at + one.len, at + len);
    parts.push({ at: start, len: end - start, from: one.from + start - one.at });
  }
  return parts;
}

/** A range that a step took off the page. Positions in it are counted from its beginning. */
interface Cut {
  origins: readonly Stretch[];
  /** The nodes that are back, by their positions. */
  taken: Set<number>;
}

/** A node of it. */
interface Removed {
  node: Node;
  pos: number;
  cut: Cut;
}

/** Two texts that say the same, node by node. Each character of an address stands for its link. */
function sameText(old: Removed, now: Node): Stretch[] {
  const places = leavesOf(old.node, old.pos).flatMap((leaf) =>
    Array.from({ length: asCode(leaf).length }, (_, at) => leaf.pos + (leaf.node.isText ? at : 0)),
  );
  const stretches: Stretch[] = [];
  let next = 0;
  for (const leaf of leavesOf(now, 0)) {
    const { length } = asCode(leaf);
    const wanted = places.slice(next, next + length);
    next += length;
    for (const [at, from] of (leaf.node.isText ? wanted : wanted.slice(0, 1)).entries()) {
      addTo(stretches, { at: leaf.pos + at, len: 1, from });
    }
  }
  return stretches;
}

/** Adds one behind the others, to the last one if it goes on. */
function addTo(stretches: Stretch[], { at, len, from }: Stretch): void {
  const last = stretches.at(-1);
  if (last && last.at + last.len === at && last.from + last.len === from) last.len += len;
  else stretches.push({ at, len, from });
}

/** What was taken off the page, until it is back. */
class Shelf {
  private readonly byNode = new Map<Node, Removed[]>();
  private readonly byText = new Map<string, Removed[]>();

  put(page: Node, from: number, to: number, origins: readonly Stretch[]): void {
    const cut = { origins, taken: new Set<number>() };
    page.nodesBetween(from, to, (node, pos) => {
      if (pos < from || pos + node.nodeSize > to) return;
      const removed = { node, pos: pos - from, cut };
      push(this.byNode, node, removed);
      const text = node.isTextblock ? textOf(node) : "";
      if (text !== "") push(this.byText, text, removed);
    });
  }

  /**
   * Where the parts of a node were that a step puts on the page. ProseMirror moves a node by using the
   * same object again. Where a block becomes another kind of block, it has the same text.
   */
  take(node: Node): Stretch[] | null {
    const same = next(this.byNode.get(node));
    if (same) return bringBack(same, [{ at: 0, len: node.nodeSize, from: same.pos }]);
    const alike = node.isTextblock || node.isText ? next(this.byText.get(textOf(node))) : undefined;
    return alike ? bringBack(alike, sameText(alike, node)) : null;
  }
}

const push = <Key>(lists: Map<Key, Removed[]>, key: Key, removed: Removed): void => {
  const list = lists.get(key);
  if (list) list.push(removed);
  else lists.set(key, [removed]);
};

/** The first that is not back yet. */
function next(list: Removed[] | undefined): Removed | undefined {
  while (list?.[0]?.cut.taken.has(list[0].pos)) list.shift();
  return list?.[0];
}

/** Notes that a node is back with all that is in it, and returns where the parts of it were. */
function bringBack({ node, pos, cut }: Removed, parts: readonly Stretch[]): Stretch[] {
  cut.taken.add(pos);
  node.descendants((_child, offset) => {
    cut.taken.add(pos + 1 + offset);
  });
  return parts.flatMap(({ at, len, from }) =>
    within(cut.origins, from, len).map((part) => ({ ...part, at: at + part.at - from })),
  );
}

/**
 * Where each part of a page was before some changes to it, as ProseMirror knows it: by the steps, and
 * by the nodes that one step takes away and another one, or the same, puts somewhere else. So nobody
 * has to guess from a text which one of two lines that say the same it is.
 */
export class Origins {
  /** In the order of the page, and none that touches the next one in both. */
  private stretches: Stretch[];
  private readonly shelf = new Shelf();

  constructor(changes: readonly Transaction[]) {
    const size = changes[0]?.before.content.size ?? 0;
    this.stretches = [{ at: 0, len: size, from: 0 }];
    for (const { steps, docs } of changes) {
      for (const [index, step] of steps.entries()) {
        const page = docs[index];
        if (page) this.follow(step, page);
      }
    }
  }

  /** The parts of a range that were on the page before. The rest is new. */
  of(at: number, len: number): Stretch[] {
    return within(this.stretches, at, len);
  }

  private follow(step: Step, page: Node): void {
    step.getMap().forEach((oldStart, oldEnd, newStart, newEnd) => {
      const cut = this.replace(newStart, oldEnd - oldStart, newEnd - newStart);
      if (oldEnd > oldStart) this.shelf.put(page, oldStart, oldEnd, cut);
    });
    if (step instanceof ReplaceStep) this.insert(step.slice, step.from);
  }

  /** Makes room, and returns what was there, counted from the beginning of the range. */
  private replace(at: number, oldLength: number, newLength: number): Stretch[] {
    const end = at + oldLength;
    const first = firstNot(this.stretches, (one) => one.at + one.len <= at);
    const behind = firstNot(this.stretches, (one) => one.at < end);
    const cut = within(this.stretches, at, oldLength);
    const touched = this.stretches.slice(first, Math.max(behind, first));
    const before = within(touched, 0, at);
    const after = within(touched, end, Infinity);
    this.stretches.splice(first, touched.length, ...before, ...after);
    if (newLength !== oldLength) {
      for (let index = first + before.length; index < this.stretches.length; index++) {
        const one = this.stretches[index];
        if (one) one.at += newLength - oldLength;
      }
    }
    return cut.map((one) => ({ ...one, at: one.at - at }));
  }

  private insert({ content, openStart }: Slice, at: number): void {
    const found: Stretch[] = [];
    const look = (node: Node, pos: number) => {
      const stretches = this.shelf.take(node);
      for (const one of stretches ?? []) addTo(found, { ...one, at: pos + one.at });
      if (!stretches) node.forEach((child, offset) => look(child, pos + 1 + offset));
    };
    content.forEach((node, offset) => look(node, at - openStart + offset));
    if (found.length === 0) return;
    const place = firstNot(this.stretches, (one) => one.at < at);
    this.stretches.splice(place, 0, ...found);
  }
}
