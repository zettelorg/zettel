import * as Y from "yjs";

/** Never part of a generated block id. */
const COPY_SEPARATOR = ".";

/** The id of a copy that could not be merged into the block it was copied from. */
export const copyId = (id: string, { client, clock }: Y.ID): string =>
  `${id}${COPY_SEPARATOR}${client}-${clock}`;

/** The id of the block that a copy was copied from, or of the block itself. */
export const originalId = (id: string): string => id.split(COPY_SEPARATOR)[0] ?? id;

/** Whose lost text a block was made for, and the clock of its first character. */
export function rescuedBy(id: string): { client: number; clock: number } | null {
  const [, client, clock] = /^r(\d+)-(\d+)/.exec(id) ?? [];
  return client === undefined ? null : { client: Number(client), clock: Number(clock) };
}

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

export const blockId = (block: Y.XmlElement): string | null => {
  const id: unknown = block.getAttribute("id");
  return typeof id === "string" ? id : null;
};
