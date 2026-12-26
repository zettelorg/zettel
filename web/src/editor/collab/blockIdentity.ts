import type { Node } from "@tiptap/pm/model";
import * as Y from "yjs";

import { idOf } from "../flat/model";
import { aroundWrites } from "./binding";
import { blockId } from "./rescue";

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
  const places = new Map(wanted.map((key, place) => [key, place]));
  const remove = (at: number) => {
    stored.splice(at, 1);
    body.delete(at, 1);
  };
  /** Whether the block at `at` goes away, or has further to go than the wanted one has to come. */
  const isInTheWay = (at: number, key: string) => {
    const place = places.get(stored[at] ?? "");
    if (place === undefined) return true;
    const other = stored.indexOf(key, at);
    return other !== -1 && place - at >= other - at;
  };
  for (const [at, key] of wanted.entries()) {
    while (at < stored.length && stored[at] !== key && isInTheWay(at, key)) remove(at);
    if (stored[at] === key) continue;
    const old = stored.indexOf(key, at);
    if (old !== -1) remove(old);
    stored.splice(at, 0, key);
    body.insert(at, [new Y.XmlElement(page.child(at).type.name)]);
  }
  while (stored.length > wanted.length) remove(wanted.length);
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
