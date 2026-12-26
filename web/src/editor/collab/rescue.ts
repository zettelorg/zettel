import * as Y from "yjs";

import type { CreateId } from "../schema/ids";
import { holdsInlineContent, insertInline } from "./inlineContent";
import { setAttributes, sizeOfAll } from "./inlinePieces";
import type { LostRun, LostText } from "./lostContent";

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

/** Text that waits for its place, as plain data: it can be stored, and put into another document. */
export interface HeldText extends LostText {
  /** Id of the block above the place where it was. `null` is the start of the page. */
  after: string | null;
}

export function toHeldText({ container: _container, above, ...text }: LostRun): HeldText {
  const block = above();
  return { ...text, after: block && blockId(block) };
}

export function fromHeldText({ after, ...text }: HeldText, fragment: Y.XmlFragment): LostRun {
  const above = () => {
    if (after === null) return null;
    const blocks = blocksOf(fragment);
    // At the end of the page if that block is gone, rather than in front of the title of a page.
    return blocks.find((block) => blockId(block) === after) ?? blocks.at(-1) ?? null;
  };
  return { ...text, container: null, above };
}

function findCopy(fragment: Y.XmlFragment, id: string | null): Y.XmlElement | undefined {
  if (id === null) return undefined;
  const candidates = blocksOf(fragment).filter(holdsInlineContent);
  return (
    candidates.find((block) => blockId(block) === id) ??
    candidates.find((block) => blockId(block) === originalId(id))
  );
}

function insertBlock(fragment: Y.XmlFragment, run: LostRun, id: string): void {
  const block = new Y.XmlElement("textBlock");
  insertBelow(fragment, run.above(), block);
  setAttributes(block, { id, kind: "paragraph", indent: run.indent });
  insertInline(block, 0, run.pieces);
}

/** Puts each run into its block, or the live copy of it, or a new block where that one was. */
export function placeRuns(
  fragment: Y.XmlFragment,
  runs: readonly LostRun[],
  createId: CreateId,
): void {
  const inserted = new Map<Y.XmlElement, number>();
  const present = new Set(blocksOf(fragment).map(blockId));
  for (const run of runs) {
    // The server has put it back already, because this browser was away.
    if (run.rescueId !== null && present.has(run.rescueId)) continue;
    const isAlive = run.container?._item?.deleted === false;
    const home = isAlive ? run.container : findCopy(fragment, run.blockId);
    if (home) {
      // Runs come in document order, so earlier runs shift later ones.
      const shift = inserted.get(home) ?? 0;
      insertInline(home, run.offset + shift, run.pieces);
      inserted.set(home, shift + sizeOfAll(run.pieces));
    } else {
      insertBlock(fragment, run, run.rescueId ?? createId());
    }
  }
}
