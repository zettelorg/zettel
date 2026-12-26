import * as Y from "yjs";

import type { CreateId } from "../schema/ids";
import { blockId, blocksOf, insertBelow, originalId } from "./blocks";
import { holdsInlineContent, insertInline, placeIn, splitAt, units } from "./inlineContent";
import { type InlinePiece, setAttributes } from "./inlinePieces";
import type { LostPiece, LostRun, LostText } from "./lostContent";
import { type Insertion, placesBesideServer } from "./serverPart";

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

/** The first character of a run names the block that is made for it, whoever makes it. */
export function rescueId({ client, pieces }: LostText): string | null {
  const first = pieces.find(({ piece }) => piece.type === "text") ?? pieces[0];
  return client === null || !first ? null : `r${client}-${first.clock}`;
}

function insertBlock(
  body: Y.XmlFragment,
  run: LostRun,
  block: Y.XmlElement,
  createId: CreateId,
): void {
  insertBelow(body, run.above(), block);
  setAttributes(block, {
    id: rescueId(run) ?? createId(),
    kind: "paragraph",
    indent: run.indent,
  });
}

/** Text with the same marks goes in at once, however it was typed. */
function inOnePiece(pieces: readonly LostPiece[]): InlinePiece[] {
  const joined: InlinePiece[] = [];
  for (const { piece } of pieces) {
    const last = joined.at(-1);
    if (last?.type === "text" && piece.type === "text" && last.marks === piece.marks) {
      last.text += piece.text;
    } else joined.push({ ...piece });
  }
  return joined;
}

interface Place {
  home: Y.XmlElement;
  insertions: Insertion[];
}

/** Where the text goes: beside what the server put back, or into its block or the live copy of it. */
function placesFor(body: Y.XmlFragment, run: LostRun): Place[] {
  const beside = placesBesideServer(blocksOf(body), run);
  if (beside.length > 0) return beside;
  const isAlive = run.container?._item?.deleted === false;
  const home = isAlive ? run.container : findCopy(body, run.blockId);
  if (!home) return [];
  return [{ home, insertions: [{ at: placeIn(home, run.context).at, pieces: run.pieces }] }];
}

/** Characters by the Yjs clocks they were typed under: the first one, and how many UTF-16 units. */
export type ClockRange = readonly [clock: number, length: number];

/** The clocks of the text among the pieces, in order and without gaps where there are none. */
function clocksOf(pieces: readonly LostPiece[]): ClockRange[] {
  const ranges: [number, number][] = [];
  for (const { clock, piece } of pieces.toSorted((a, b) => a.clock - b.clock)) {
    if (piece.type !== "text") continue;
    const last = ranges.at(-1);
    if (last && last[0] + last[1] === clock) last[1] += piece.text.length;
    else ranges.push([clock, piece.text.length]);
  }
  return ranges;
}

/** Lost text that is back, by the Yjs clocks of this client. */
export interface PutBack {
  /**
   * The characters that are back, as they were first typed. Not those that the server had put back
   * already, nor those their author had deleted. Page links and the like are not among them.
   */
  clocks: ClockRange[];
  /** The clock of whatever the text began with, a page link too. */
  origin: number;
  /** What was written for it. */
  inserted: ClockRange[];
}

/** Does something, and returns the clocks that the document's own client used for it. */
function recordClocks(doc: Y.Doc | null, act: () => void): ClockRange {
  const clock = () => (doc ? Y.getState(doc.store, doc.clientID) : 0);
  const before = clock();
  act();
  return [before, clock() - before];
}

type Planned = Insertion & { made: ClockRange[] };

/**
 * Inserts in the order the text reads, each part at once: the server looks for it like that in what
 * the update adds.
 */
function insertAll(home: Y.XmlElement, planned: readonly Planned[]): PutBack[] {
  const size = () => units(home).length;
  const before = size();
  return planned
    .toSorted((a, b) => a.at - b.at)
    .map(({ at, pieces, made }) => {
      const shifted = at + size() - before;
      const hasNodes = pieces.some(({ piece }) => piece.type === "node");
      // Before anything is recorded: what others typed there does not belong to this text.
      if (hasNodes && home.nodeName !== "codeBlock") splitAt(home, shifted);
      const inserted = recordClocks(home.doc, () =>
        insertInline(home, shifted, inOnePiece(pieces)),
      );
      const origin = pieces[0]?.clock ?? 0;
      return { clocks: clocksOf(pieces), origin, inserted: [...made, inserted] };
    });
}

/** Puts back all of the text, in new blocks where nothing is left of the old ones. */
export function placeRuns(
  body: Y.XmlFragment,
  runs: readonly LostRun[],
  createId: CreateId,
): PutBack[] {
  const planned = new Map<Y.XmlElement, Planned[]>();
  const plan = ({ home, insertions }: Place, made: ClockRange[]) => {
    const all = insertions.map((insertion) => ({ ...insertion, made }));
    planned.set(home, [...(planned.get(home) ?? []), ...all]);
  };
  for (const run of runs) {
    const places = placesFor(body, run);
    for (const place of places) plan(place, []);
    if (places.length > 0) continue;
    const home = new Y.XmlElement("textBlock");
    const made = recordClocks(body.doc, () => insertBlock(body, run, home, createId));
    plan({ home, insertions: [{ at: 0, pieces: run.pieces }] }, [made]);
  }
  return Array.from(planned).flatMap(([home, insertions]) => insertAll(home, insertions));
}
