import * as Y from "yjs";

/** Never part of a generated block id. */
const COPY_SEPARATOR = ".";

/** The id of a copy that could not be merged into the block it was copied from. */
export const copyId = (id: string, { client, clock }: Y.ID): string =>
  `${id}${COPY_SEPARATOR}${client}-${clock}`;

/** The id of the block that a copy was copied from, or of the block itself. */
export const originalId = (id: string): string => id.split(COPY_SEPARATOR)[0] ?? id;

/** `null` is the start of the page. */
export function insertBelow(
  body: Y.XmlFragment,
  above: Y.XmlElement | null,
  block: Y.XmlElement,
): void {
  body.insert(above ? body.toArray().indexOf(above) + 1 : 0, [block]);
}

export const blocksOf = (fragment: Y.XmlFragment): Y.XmlElement[] =>
  fragment.toArray().filter((child) => child instanceof Y.XmlElement);

export const blockId = (block: Y.XmlElement): string | null => {
  const id: unknown = block.getAttribute("id");
  return typeof id === "string" ? id : null;
};
