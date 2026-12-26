import * as Y from "yjs";

import type { PageId } from "@/api/types";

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

interface Run {
  clock: number;
  text: string;
}

/** The text of this client that is in the document, place by place, in the order it reads. */
function* runsOf(type: Listed, client: number): Generator<Run[]> {
  const runs: Run[] = [];
  for (let item = type._start; item !== null; item = item.right) {
    if (item.deleted) continue;
    const { content, id } = item;
    if (content instanceof Y.ContentString && id.client === client) {
      runs.push({ clock: id.clock, text: content.str });
    }
    if (content instanceof Y.ContentType) yield* runsOf(listed(content), client);
  }
  if (runs.length > 0) yield runs;
}

/** Yjs types what a document holds as `any`. Every such thing lists its children. */
const listed = ({ type }: Y.ContentType): Listed => type;

/** The part of a run that was typed at `from` or later. */
const since = ({ clock, text }: Run, from: number): Run => {
  const skip = Math.min(Math.max(from - clock, 0), text.length);
  return { clock: clock + skip, text: text.slice(skip) };
};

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
      const id = text(block.getAttribute("id"));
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
    return isMade && before.get(text(block.getAttribute("id")) ?? "") === wholeText(block);
  });
  return new Set(moved.map(({ block }) => block));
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
  const client = body.doc?.clientID ?? 0;
  const spans = updates.map((update) => {
    const { from, to } = Y.parseUpdateMeta(update);
    return { from: from.get(client) ?? null, to: to.get(client) ?? 0 };
  });
  const first = firstClock(updates, client);
  const lines: string[] = [];
  const typed: Run[] = [];
  for (const { item, block } of blocksOf(body)) {
    if (skip.has(block)) continue;
    const name = item.id.client === client && item.id.clock >= first ? nameOf(block) : null;
    if (name !== null) lines.push(name);
    for (const place of runsOf(block, client)) {
      const unsent = place.map((run) => since(run, first)).filter((run) => run.text !== "");
      if (unsent.length === 0) continue;
      lines.push(unsent.map((run) => run.text).join(""));
      typed.push(...unsent);
    }
  }
  const hasWords = ({ from, to }: { from: number | null; to: number }) =>
    from !== null && typed.some((run) => run.clock < to && run.clock + run.text.length > from);
  return { text: lines.join("\n"), others: spans.filter((span) => !hasWords(span)).length };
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
 * What is shown for copying: of a page that the server was put back under, all of it, since stored
 * text is missing there too. Else what `updates`, the changes that are not stored, would have brought.
 */
export function textToOffer(
  body: Y.XmlFragment,
  why: OfferReason,
  updates: readonly Uint8Array[],
  skip?: ReadonlySet<Block>,
): UnsentText {
  return why === "restored" ? { text: wholeText(body), others: 0 } : unsentIn(body, updates, skip);
}
