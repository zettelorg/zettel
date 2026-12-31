import * as Y from "yjs";

import type { PageId } from "@/api/types";

import { readId } from "../schema/ids";
import type { OfferReason } from "./machine";

/**
 * Text that the server has not stored, in words a person can copy. This is the one place that reads
 * it out of a document, and it does so before that document is given up.
 */

/** What of a page is not stored. */
export interface UnsentText {
  /** The words, one line for each place they were typed in. */
  text: string;
  /** Changes without words to show for them: text that was moved, deleted or formatted. */
  others: number;
}

/** Words that are not stored, by the place they were typed in. */
export interface UnsentLine {
  text: string;
  /** The clock after the last thing in them that is not stored: whoever has all below it has them. */
  until: number;
}

/**
 * The same as a tab keeps it for after a reload, when its document is gone and only the page as the
 * server has it can say what of this arrived. That is told by the clocks of the client that wrote
 * it, and not by the words, which can stand on the page more than once.
 */
export interface UnsentLines {
  client: number;
  /** What this client wrote below this clock was stored when the lines were read. */
  first: number;
  lines: readonly UnsentLine[];
}

/** Unsent text on screen for copying, until the person closes it. */
export interface CopyOffer extends UnsentText {
  /** Tells two offers apart. */
  id: number;
  page: PageId;
  /** The client id of the document the text is from. A later offer of the same one takes its place. */
  document: number;
  why: OfferReason;
}

/** Anything in a document that has children in an order: a page, a block, a line of text. */
interface Listed {
  _start: Y.Item | null;
}

/** Letters of this client that are not stored, by the clock of the first of them. */
interface Run {
  clock: number;
  text: string;
}

/** Letters that stand together in a line. `clock`: as in a `Run`, or `null` for any other letters. */
interface Piece {
  clock: number | null;
  text: string;
}

const isUnsent = ({ clock }: Piece): boolean => clock !== null;

/** The letters among `pieces` that are not stored. */
const unsentOf = (pieces: readonly Piece[]): Run[] =>
  pieces.flatMap(({ clock, text }) => (clock === null ? [] : [{ clock, text }]));

/** Letters that one client wrote together, as what is stored of them and what is not. */
function piecesOf({ client, clock }: Y.ID, str: string, own: number, from: number): Piece[] {
  // What this client wrote before `from` is stored, like what others wrote.
  const stored = client === own ? Math.min(Math.max(from - clock, 0), str.length) : str.length;
  const pieces: Piece[] = [
    { clock: null, text: str.slice(0, stored) },
    { clock: clock + stored, text: str.slice(stored) },
  ];
  return pieces.filter(({ text }) => text !== "");
}

/**
 * The lines that have letters of this client from the clock `from` on, each as all that it reads,
 * whoever wrote it, in the order it reads.
 */
function* linesOf(type: Listed, client: number, from: number): Generator<Piece[]> {
  const pieces: Piece[] = [];
  for (let item = type._start; item !== null; item = item.right) {
    if (item.deleted) continue;
    const { content, id } = item;
    if (content instanceof Y.ContentString) pieces.push(...piecesOf(id, content.str, client, from));
    if (content instanceof Y.ContentType) yield* linesOf(listed(content), client, from);
  }
  if (pieces.some(isUnsent)) yield pieces;
}

const isLetter = (letter: string | undefined): boolean =>
  letter !== undefined && !/\s/.test(letter);

/**
 * The words of a line that are not stored, as the person saw them: everything from the first to the
 * last unsent letter, and on to the ends of the words that these stand in.
 *
 * Not the unsent letters alone, by their author. A letter in the middle of a word can be somebody
 * else's: two people type in one line, or the server has put a letter back. The word would be shown
 * with a hole in it. Such a letter came from the server, so it is stored: no letter that is not
 * stored is ever left out. What this shows too much is stored text: the rest of the words at both
 * ends, and whatever stands between two unsent places of one line.
 */
function wordsOf(pieces: readonly Piece[]): string {
  const line = pieces.map(({ text }) => text).join("");
  const lengths = pieces.map(({ text }) => text.length);
  const before = (index: number) =>
    lengths.slice(0, index).reduce((sum, length) => sum + length, 0);
  const first = pieces.findIndex(isUnsent);
  const last = pieces.findLastIndex(isUnsent);
  let [start, end] = [before(first), before(last + 1)];
  while (isLetter(line[start]) && isLetter(line[start - 1])) start -= 1;
  while (isLetter(line[end - 1]) && isLetter(line[end])) end += 1;
  return line.slice(start, end);
}

/** Yjs types what a document holds as `any`. Every such thing lists its children. */
const listed = ({ type }: Y.ContentType): Listed => type;

/** A block of the page, as far as an offer reads it. */
export interface Block extends Listed {
  nodeName: string;
  getAttribute: (name: string) => unknown;
}

/** The blocks of a page, top to bottom, each with the item that holds it. */
function* blocksOf(body: Listed): Generator<{ item: Y.Item; block: Block }> {
  for (let item = body._start; item !== null; item = item.right) {
    if (item.deleted || !(item.content instanceof Y.ContentType)) continue;
    const { type } = item.content;
    if (type instanceof Y.XmlElement) yield { item, block: type };
  }
}

const text = (value: unknown): string | null =>
  typeof value === "string" && value !== "" ? value : null;

/** What a block without text is called in an offer: a file by its name, a picture by its words. */
function nameOf(block: Block): string | null {
  if (block.nodeName === "file") return `File: ${text(block.getAttribute("name")) ?? "no name"}`;
  if (block.nodeName !== "image") return null;
  const alt = text(block.getAttribute("alt"));
  return alt === null ? "A picture" : `Picture: ${alt}`;
}

/** Where this client's content begins in `updates`, or infinity when they bring none. */
const firstClock = (updates: readonly Uint8Array[], client: number): number =>
  Math.min(...updates.map((update) => Y.parseUpdateMeta(update).from.get(client) ?? Infinity));

/** How each block of the page reads, by its id. */
export const blockTexts = (body: Y.XmlFragment): Map<string, string> =>
  new Map(
    [...blocksOf(body)].flatMap(({ block }) => {
      const id = readId(block.getAttribute("id"));
      return id === null ? [] : [[id, wholeText(block)]];
    }),
  );

/**
 * The blocks that this client made in `updates` and that read just as a block of the same id did
 * `before`: they were moved, and nothing in them was written.
 */
export function movedIn(
  body: Y.XmlFragment,
  updates: readonly Uint8Array[],
  before: ReadonlyMap<string, string>,
): Set<Block> {
  const client = body.doc?.clientID ?? 0;
  const from = firstClock(updates, client);
  const moved = [...blocksOf(body)].filter(({ item, block }) => {
    const isMade = item.id.client === client && item.id.clock >= from;
    return isMade && before.get(readId(block.getAttribute("id")) ?? "") === wholeText(block);
  });
  return new Set(moved.map(({ block }) => block));
}

/** How many of `updates` brought none of the letters in `typed`. */
function wordless(updates: readonly Uint8Array[], client: number, typed: readonly Run[]): number {
  const hasWords = (update: Uint8Array): boolean => {
    const { from, to } = Y.parseUpdateMeta(update);
    const [start, end] = [from.get(client), to.get(client) ?? 0];
    if (start === undefined) return false;
    return typed.some((run) => run.clock < end && run.clock + run.text.length > start);
  };
  return updates.filter((update) => !hasWords(update)).length;
}

/** The unsent lines of the page, and the letters in them that are not stored. */
function readUnsent(
  body: Y.XmlFragment,
  updates: readonly Uint8Array[],
  skip: ReadonlySet<Block>,
): UnsentLines & { typed: Run[] } {
  const client = body.doc?.clientID ?? 0;
  const first = firstClock(updates, client);
  const lines: UnsentLine[] = [];
  const typed: Run[] = [];
  for (const { item, block } of blocksOf(body)) {
    if (skip.has(block)) continue;
    const name = item.id.client === client && item.id.clock >= first ? nameOf(block) : null;
    if (name !== null) lines.push({ text: name, until: item.id.clock + 1 });
    for (const pieces of linesOf(block, client, first)) {
      const runs = unsentOf(pieces);
      const until = Math.max(...runs.map(({ clock, text }) => clock + text.length));
      lines.push({ text: wordsOf(pieces), until });
      typed.push(...runs);
    }
  }
  return { client, first, lines, typed };
}

/**
 * What `updates`, the changes of this document's own client that are not stored, would have brought:
 * the words that are still on the page, and how many of the changes have none. A file or a picture
 * that they brought is named. Blocks in `skip` are left out.
 */
export function unsentIn(
  body: Y.XmlFragment,
  updates: readonly Uint8Array[],
  skip: ReadonlySet<Block> = new Set(),
): UnsentText {
  const { client, lines, typed } = readUnsent(body, updates, skip);
  return {
    text: lines.map(({ text }) => text).join("\n"),
    others: wordless(updates, client, typed),
  };
}

/** The words among them, line by line, with what tells later whether each was stored. */
export function unsentLinesIn(
  body: Y.XmlFragment,
  updates: readonly Uint8Array[],
): UnsentLines | null {
  const { client, first, lines } = readUnsent(body, updates, new Set());
  return lines.length === 0 ? null : { client, first, lines };
}

/** Everything that reads as text in a page or in a block of it, whoever typed it. */
export function wholeText(body: Listed): string {
  const lines: string[] = [];
  const walk = (type: Listed): void => {
    let line = "";
    for (let item = type._start; item !== null; item = item.right) {
      if (item.deleted) continue;
      if (item.content instanceof Y.ContentString) line += item.content.str;
      if (item.content instanceof Y.ContentType) walk(listed(item.content));
    }
    if (line !== "") lines.push(line);
  };
  walk(body);
  return lines.join("\n");
}

/**
 * The reasons for which all of a page is offered: this tab has what the server has not. Of a page
 * that is gone only to whoever made it, which `Offering` decides.
 */
const WHOLE: ReadonlySet<OfferReason> = new Set<OfferReason>([
  "restored",
  "gone_own",
  "gone_saved",
]);

/**
 * What is shown for copying: of a page that the server was put back under, or of an own page that
 * is gone, all of it, since stored text is missing there too. Else what `updates`, the changes that
 * are not stored, would have brought.
 */
export function textToOffer(
  body: Y.XmlFragment,
  why: OfferReason,
  updates: readonly Uint8Array[],
  skip?: ReadonlySet<Block>,
): UnsentText {
  return WHOLE.has(why) ? { text: wholeText(body), others: 0 } : unsentIn(body, updates, skip);
}
