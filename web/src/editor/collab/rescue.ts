import * as Y from "yjs";

import type { BlockId } from "@/api/types";

import { nowhere, type Spot } from "./beside";
import { type CreateId, originalId, rescuedBy, rescueName } from "../schema/ids";
import { blockId, blocksOf, insertBelow } from "./blocks";
import { holdsInlineContent, insertInline, placeIn, splitAt, units } from "./inlineContent";
import { setAttributes } from "./inlinePieces";
import type { LostPiece, LostRun, LostText } from "./lostContent";
import { type Insertion, placesBesideServer } from "./serverPart";
import { firstNot, type Link } from "./spans";

/** Text that waits for its place, as plain data: it can be stored, and put into another document. */
export interface HeldText extends LostText {
  /** Id of the block above the place where it was. `null` is the start of the page. */
  after: string | null;
}

export function toHeldText({
  container: _container,
  writer: _writer,
  beside: _beside,
  torn: _torn,
  above,
  ...text
}: LostRun): HeldText {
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
  return {
    ...text,
    container: null,
    above,
    writer: null,
    beside: nowhere,
    torn: { letters: 0, isAll: false },
  };
}

/** The blocks on a page by what they can be asked for. It is read once, however much there is to place. */
class Homes {
  /** The blocks made for lost text. */
  readonly rescued: Y.XmlElement[] = [];
  private readonly byId = new Map<string, Y.XmlElement>();
  private readonly byName = new Map<string, Y.XmlElement>();

  constructor(body: Y.XmlFragment) {
    for (const block of blocksOf(body)) this.add(block);
  }

  add(block: Y.XmlElement): void {
    const id = blockId(block);
    if (id === null || !holdsInlineContent(block)) return;
    const name = originalId(id);
    if (!this.byId.has(id)) this.byId.set(id, block);
    if (!this.byName.has(name)) this.byName.set(name, block);
    if (rescuedBy(id)) this.rescued.push(block);
  }

  /** The block, or one that is a copy of the same. */
  find(id: BlockId | null): Y.XmlElement | undefined {
    if (id === null) return undefined;
    const name = originalId(id);
    return this.byId.get(id) ?? this.byId.get(name) ?? this.byName.get(name);
  }
}

/** The first character of a run names the block that is made for it, whoever makes it. */
export function rescueId({ client, pieces }: LostText): BlockId | null {
  const first = pieces.find(({ piece }) => piece.type === "text") ?? pieces[0];
  return client === null || !first ? null : rescueName({ client, clock: first.clock });
}

function insertBlock(body: Y.XmlFragment, run: LostRun, block: Y.XmlElement, id: BlockId): void {
  insertBelow(body, run.above(), block);
  setAttributes(block, { id, kind: "paragraph", indent: run.indent });
}

interface Place {
  home: Y.XmlElement;
  insertions: Insertion[];
}

/** Finds where the text around a lost one is now. */
export interface Follow {
  /** By its letters, wherever somebody has written them again. */
  beside: (run: LostRun) => Spot | null;
  /** By what it says, in what others have just written. */
  text: (run: LostRun) => Spot | null;
}

/** Where the text goes: where what was around it is now, or into its block or the live copy of it. */
function placesIn(homes: Homes, run: LostRun, follow: Follow): Place[] {
  const placeAt = ({ home, at }: Spot): Place => ({
    home,
    insertions: [{ at, pieces: run.pieces }],
  });
  const found = follow.beside(run);
  if (found) return [placeAt(found)];
  const isAlive = run.container?._item?.deleted === false;
  const home = isAlive ? run.container : homes.find(run.blockId);
  if (home) return [placeAt({ home, at: placeIn(home, run.context).at })];
  const other = follow.text(run);
  return other ? [placeAt(other)] : [];
}

/** Characters by the Yjs clocks they were typed under: the first one, and how many UTF-16 units. */
export type ClockRange = readonly [clock: number, length: number];

/**
 * The clocks of the text among the pieces, in the order in which it reads. The server looks for the
 * characters of each range next to each other, so what was typed in between begins another one.
 */
function clocksOf(pieces: readonly LostPiece[]): ClockRange[] {
  const ranges: [number, number][] = [];
  for (const { clock, piece } of pieces) {
    if (piece.type !== "text") continue;
    const last = ranges.at(-1);
    if (last && last[0] + last[1] === clock) last[1] += piece.text.length;
    else ranges.push([clock, piece.text.length]);
  }
  return ranges;
}

/** What was typed at one place and is written at another one, by the Yjs clocks of this client. */
export interface Copy {
  /** Each character of a text has its own clock. A page link, or a block, has the first one. */
  original: ClockRange;
  written: ClockRange;
}

/** Lost text that is back. */
export interface PutBack {
  /**
   * The characters that are back, as they were first typed. Not those that the server had put back
   * already, nor those their author had deleted. Page links and the like are not among them. In the
   * order in which they read.
   */
  clocks: ClockRange[];
  /** The same, and the page links. */
  copies: Copy[];
  /**
   * What was written around them: their marks, and the block and its text if there was none. It goes with what was
   * typed first, and says nothing itself.
   */
  around: Copy[];
  /** The name of the block that was made for it. */
  block: string | null;
  /** Of what it is a copy, and what was behind a page link of it and had to be written again. */
  links: Link[];
}

/** Does something, and returns the clocks that the document's own client used for it. */
function recordClocks({ doc }: Y.XmlFragment, act: () => void): ClockRange {
  const clock = () => (doc ? Y.getState(doc.store, doc.clientID) : 0);
  const before = clock();
  act();
  return [before, clock() - before];
}

/** Where the text itself is in what was written, and where its marks are and what holds it. */
function partsOf({ doc }: Y.XmlFragment, [start, length]: ClockRange) {
  const parts: { text: ClockRange[]; around: ClockRange[] } = { text: [], around: [] };
  const structs = doc?.store.clients.get(doc.clientID) ?? [];
  for (const struct of structs.slice(firstNot(structs, ({ id }) => id.clock <= start) - 1)) {
    const from = Math.max(struct.id.clock, start);
    const end = Math.min(struct.id.clock + struct.length, start + length);
    const content = struct instanceof Y.Item && from < end ? struct.content : null;
    if (content instanceof Y.ContentString) parts.text.push([from, end - from]);
    else if (content) parts.around.push([from, end - from]);
  }
  return parts;
}

/** Writes one piece, and returns what became of it. */
function insertPiece(
  home: Y.XmlElement,
  at: number,
  { clock, piece }: LostPiece,
): Pick<PutBack, "copies" | "around"> {
  const written = recordClocks(home, () => insertInline(home, at, [piece]));
  if (piece.type === "node") return { copies: [{ original: [clock, 1], written }], around: [] };
  const { text, around } = partsOf(home, written);
  let from = clock;
  const copies = text.map((part) => {
    const original = [from, part[1]] as const;
    from += part[1];
    return { original, written: part };
  });
  return { copies, around: around.map((part) => ({ original: [clock, 1], written: part })) };
}

type Planned = Insertion & Pick<PutBack, "block"> & Pick<LostRun, "writer"> & { made: Copy[] };

const linkOf = (writer: number, own: number, { original, written }: Copy): Link => ({
  from: { client: writer, clock: original[0], len: original[1] },
  to: { client: own, clock: written[0], len: original[1] },
});

/**
 * Inserts in the order the text reads, each part at once: the server looks for it like that in what
 * the update adds.
 */
function insertAll(home: Y.XmlElement, planned: readonly Planned[]): PutBack[] {
  const size = () => units(home).length;
  const before = size();
  const own = home.doc?.clientID;
  return planned
    .toSorted((a, b) => a.at - b.at)
    .map(({ at, pieces, block, made, writer }) => {
      const hasNodes = pieces.some(({ piece }) => piece.type === "node");
      // Before anything is recorded: what others typed there does not belong to this text.
      const isSplit = hasNodes && home.nodeName !== "codeBlock";
      const moved = isSplit ? splitAt(home, at + size() - before) : [];
      const done = pieces.map((piece) => insertPiece(home, at + size() - before, piece));
      const copies = done.flatMap((one) => one.copies);
      const isKnown = writer !== null && own !== undefined;
      return {
        block,
        links: [...moved, ...(isKnown ? copies.map((copy) => linkOf(writer, own, copy)) : [])],
        clocks: clocksOf(pieces),
        copies,
        around: [...made, ...done.flatMap(({ around }) => around)],
      };
    });
}

/** Puts back all of the text, in new blocks where nothing is left of the old ones. */
export function placeRuns(
  body: Y.XmlFragment,
  runs: readonly LostRun[],
  createId: CreateId,
  follow: Follow,
): PutBack[] {
  const homes = new Homes(body);
  const planned = new Map<Y.XmlElement, Planned[]>();
  const plan = ({ home, insertions }: Place, from: Omit<Planned, keyof Insertion>) => {
    const all = insertions.map((insertion) => ({ ...insertion, ...from }));
    const known = planned.get(home);
    if (known) known.push(...all);
    else planned.set(home, all);
  };
  for (const run of runs) {
    const { pieces, writer } = run;
    const beside = placesBesideServer(homes.rescued, run);
    const places = beside.length > 0 ? beside : placesIn(homes, run, follow);
    for (const place of places) plan(place, { block: null, made: [], writer });
    if (places.length > 0) continue;
    const home = new Y.XmlElement("textBlock");
    const block = rescueId(run) ?? createId();
    const written = recordClocks(body, () => insertBlock(body, run, home, block));
    homes.add(home);
    // An undo reverts that last.
    const first = Math.min(...pieces.map(({ clock }) => clock));
    const made = [{ original: [first, 1], written } as const];
    plan({ home, insertions: [{ at: 0, pieces }] }, { block, made, writer });
  }
  return Array.from(planned).flatMap(([home, insertions]) => insertAll(home, insertions));
}
