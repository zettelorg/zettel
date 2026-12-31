import { partOf } from "@/lib/drafts";

import type { UnsentLine } from "./copy-offer";
import type { PageNow } from "./kept-text";
import type { WordsToKeep } from "./work";

/**
 * What of the words that a tab has kept (`kept-text.ts`) did not arrive on their page. Only a tab that
 * finds such words when it is loaded fetches this. It imports nothing that runs from the rest of the
 * editor, which the bundler would cut in two for it.
 */

const linesOf = (text: string): string[] => text.split("\n").filter((line) => line.trim() !== "");

/** The lines that the page does not have as a line of its own. Two of one kind need two. */
function notOn(page: string, lines: readonly UnsentLine[]): string[] {
  const there = linesOf(page).map((line) => line.trim());
  return lines.flatMap(({ text }) => {
    const at = there.indexOf(text.trim());
    if (at < 0) return [text];
    there.splice(at, 1);
    return [];
  });
}

/**
 * Which of the words did not arrive, by the page as it is now. The server has a change of a client
 * if it has everything of that client up to there: the same rule as `Unsettled.dropCovered`.
 *
 * Only when the page has less of the client than was stored already is it another document, which
 * was started over: its clocks say nothing about this client then, and the lines are looked for.
 */
export function missingOn(
  page: Extract<PageNow, { is: "there" }>,
  words: WordsToKeep,
): readonly string[] {
  if (words.are === "given_up") return linesOf(words.text);
  const { client, first, lines } = words;
  const stored = page.storedOf(client);
  if (stored < first) return notOn(page.text(), lines);
  return lines.flatMap(({ text, until }) => (until > stored ? [text] : []));
}

/** All the words, for a page that does not say what of them it has. */
const allOf = (words: WordsToKeep): readonly string[] =>
  words.are === "given_up" ? linesOf(words.text) : words.lines.map(({ text }) => text);

const items = (kept: unknown): unknown[] => (Array.isArray(kept) ? kept : []);
const clockIn = (value: unknown): number | null =>
  typeof value === "number" && Number.isSafeInteger(value) ? value : null;

/** Words as they were written down, read as nothing more than text that anybody can have edited. */
function wordsFrom(kept: unknown): WordsToKeep[] {
  const [are, text] = [partOf(kept, "are"), partOf(kept, "text")];
  if (are === "given_up") return typeof text === "string" ? [{ are, text }] : [];
  const [client, first] = [clockIn(partOf(kept, "client")), clockIn(partOf(kept, "first"))];
  if (are !== "sending" || client === null || first === null) return [];
  const lines = items(partOf(kept, "lines")).flatMap((line): UnsentLine[] => {
    const [said, until] = [partOf(line, "text"), clockIn(partOf(line, "until"))];
    return typeof said === "string" && until !== null ? [{ text: said, until }] : [];
  });
  return [{ are, client, first, lines }];
}

/** Which of the words that were kept of a page did not arrive there: all, for a page that does not say. */
export function missingOf(kept: readonly unknown[], now: PageNow): readonly string[] {
  const words = kept.flatMap(wordsFrom);
  return now.is === "there" ? words.flatMap((one) => missingOn(now, one)) : words.flatMap(allOf);
}
