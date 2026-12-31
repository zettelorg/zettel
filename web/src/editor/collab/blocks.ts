import * as Y from "yjs";

import type { BlockId } from "@/api/types";

import { readId } from "../schema/ids";

/** `null` is the start of the page. */
export function insertBelow(
  body: Y.XmlFragment,
  above: Y.XmlElement | null,
  block: Y.XmlElement,
): void {
  body.insertAfter(above, [block]);
}

/** Without a search for its place, as there can be thousands. */
export function removeBlock({ _item: item, doc }: Y.XmlElement): void {
  if (item && doc) doc.transact((transaction) => item.delete(transaction));
}

export const blocksOf = (fragment: Y.XmlFragment): Y.XmlElement[] =>
  fragment.toArray().filter((child) => child instanceof Y.XmlElement);

/** The element an item is, dead or alive. */
export function elementIn({ content }: Y.Item): Y.XmlElement | null {
  const type = content instanceof Y.ContentType ? content.type : null;
  return type instanceof Y.XmlElement ? type : null;
}

/** The id of a block. One that holds a text that is no id has none. */
export const blockId = (block: Y.XmlElement): BlockId | null => readId(block.getAttribute("id"));

/** Whether the element is somewhere in one of the others, and not one of them itself. */
export function isInside(element: Y.XmlElement | null, others: ReadonlySet<unknown>): boolean {
  let parent = element?.parent ?? null;
  while (parent instanceof Y.XmlElement && !others.has(parent)) parent = parent.parent;
  return others.has(parent);
}
