import type { Node } from "@tiptap/pm/model";
import * as Y from "yjs";

import { idOf } from "../flat/model";
import { aroundWrites } from "./binding";
import { blockId } from "./blocks";

/** What makes a block the same: a paragraph that became code is another element. */
const keyOf = (type: string, id: string | null) => (id === null ? null : `${type} ${id}`);

/** The keys, or null when one is missing or there twice, as between a merge and its repair. */
function distinct(keys: readonly (string | null)[]): string[] | null {
  const known = keys.filter((key) => key !== null);
  return known.length === keys.length && new Set(known).size === keys.length ? known : null;
}

/** Whether every block still has its place, as after most edits. */
const isAligned = (stored: readonly (string | null)[], wanted: readonly (string | null)[]) =>
  stored.length === wanted.length && stored.every((key, at) => key === wanted[at]);

/** The blocks in Yjs, on their way to the order of those on the page. */
class Alignment {
  private readonly body: Y.XmlFragment;
  /** The keys of the blocks in Yjs. */
  private readonly stored: string[];
  private readonly places: ReadonlyMap<string, number>;

  constructor(body: Y.XmlFragment, stored: string[], wanted: readonly string[]) {
    this.body = body;
    this.stored = stored;
    this.places = new Map(wanted.map((key, place) => [key, place]));
  }

  private remove(at: number): void {
    this.stored.splice(at, 1);
    this.body.delete(at, 1);
  }

  /** Whether the block at `at` goes away, or has further to go than the wanted one has to come. */
  private isInTheWay(at: number, key: string): boolean {
    const found = this.stored[at];
    if (found === undefined || found === key) return false;
    const place = this.places.get(found);
    if (place === undefined) return true;
    const other = this.stored.indexOf(key, at);
    return other !== -1 && place - at >= other - at;
  }

  /** Puts a block of that key at `at`, an empty one if the one there is has to move. */
  place(at: number, key: string, type: string): void {
    while (this.isInTheWay(at, key)) this.remove(at);
    if (this.stored[at] === key) return;
    const old = this.stored.indexOf(key, at);
    if (old !== -1) this.remove(old);
    this.stored.splice(at, 0, key);
    this.body.insert(at, [new Y.XmlElement(type)]);
  }

  /** Removes what is behind the last block of the page. */
  end(length: number): void {
    while (this.stored.length > length) this.remove(length);
  }
}

/**
 * Gives the blocks in Yjs the order and the ids of those on the page. Blocks that are new, or that
 * have to move, become empty elements, which the binding fills right after.
 */
function align(body: Y.XmlFragment, page: Node): void {
  const storedKeys = body
    .toArray()
    .map((child) => (child instanceof Y.XmlElement ? keyOf(child.nodeName, blockId(child)) : null));
  const wantedKeys = page.children.map((node) => keyOf(node.type.name, idOf(node)));
  if (isAligned(storedKeys, wantedKeys)) return;
  const [stored, wanted] = [distinct(storedKeys), distinct(wantedKeys)];
  if (!stored || !wanted) return;
  const alignment = new Alignment(body, stored, wanted);
  for (const [at, key] of wanted.entries()) alignment.place(at, key, page.child(at).type.name);
  alignment.end(wanted.length);
}

/**
 * The binding knows blocks by what is in them, not by their id. Where few blocks stay as they are
 * it takes one block for another and writes the text of the one into the other, so what somebody
 * types meanwhile ends up in the wrong block.
 */
export const BlockIdentity = aroundWrites("blockIdentity", (write, page, _transaction, body) => {
  align(body, page);
  write();
});
