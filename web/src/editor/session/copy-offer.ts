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

const GIVEN_UP: ReadonlySet<OfferReason> = new Set<OfferReason>([
  "id_taken",
  "started_over",
  "restored",
  "forbidden",
  "gone",
]);

/**
 * Whether an offer for this reason is made for a document that is given up with it: the text is
 * then nowhere else, and stays as it was. Else the document is still in the tab, and the offer
 * shows what of it is unsent now.
 */
export const givesUp = (why: OfferReason): boolean => GIVEN_UP.has(why);

/** Whether the offer holds the only copy of its text. */
export const isKept = ({ why }: Pick<CopyOffer, "why">): boolean => givesUp(why);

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

/**
 * What `updates`, the changes of this document's own client that are not stored, would have brought:
 * the words that are still on the page, and how many of the changes have none.
 */
export function unsentIn(body: Y.XmlFragment, updates: readonly Uint8Array[]): UnsentText {
  const client = body.doc?.clientID ?? 0;
  const spans = updates.map((update) => {
    const { from, to } = Y.parseUpdateMeta(update);
    return { from: from.get(client) ?? null, to: to.get(client) ?? 0 };
  });
  const first = spans.find(({ from }) => from !== null)?.from ?? Number.POSITIVE_INFINITY;
  const lines: string[] = [];
  const typed: Run[] = [];
  for (const place of runsOf(body, client)) {
    const unsent = place.map((run) => since(run, first)).filter(({ text }) => text !== "");
    if (unsent.length === 0) continue;
    lines.push(unsent.map(({ text }) => text).join(""));
    typed.push(...unsent);
  }
  const hasWords = ({ from, to }: { from: number | null; to: number }) =>
    from !== null && typed.some(({ clock, text }) => clock < to && clock + text.length > from);
  return { text: lines.join("\n"), others: spans.filter((span) => !hasWords(span)).length };
}

/** Everything that reads as text on the page, whoever typed it. */
export function wholeText(body: Y.XmlFragment): string {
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
): UnsentText {
  return why === "restored" ? { text: wholeText(body), others: 0 } : unsentIn(body, updates);
}
