import type { QueryRead, ReadAs } from "@/api/types";
import {
  RANGES_UNDERSTOOD,
  type ListState,
  type PickerKind,
  type TextFailure,
  type Unread,
} from "@/features/search";

import type { NearRows } from "./near";
import { described, type Row } from "./rows";
import type { Note, TextNote } from "./view";

/**
 * What the switcher says about its list, in words: why nothing is listed, what is not searched or
 * not yet, and what was not understood. This is the one place that writes those sentences. The
 * screen shows them under the list and a screen reader hears the same ones, so that neither is
 * told "nothing found" where nobody looked.
 */

/** What a filter names, one and many. */
const things = {
  in: ["page", "pages"],
  space: ["space", "spaces"],
  tag: ["tag", "tags"],
  by: ["person", "people"],
  edited: ["time", "times"],
  created: ["time", "times"],
} as const satisfies Record<PickerKind, readonly [string, string]>;

const failures = {
  refused: "The server cannot search right now.",
  unreachable: "The server did not answer, so the text of pages was not searched.",
  // About what was typed, and what to do about it: nothing is wrong with the server.
  too_broad: "This search matches too much to look through. Add a word or a filter.",
} as const satisfies Record<TextFailure, string>;

const notes = {
  reading: "Reading the titles of this workspace…",
  unavailable:
    "Titles cannot be searched in this browser. Recent pages, favourites and the text of pages still work.",
  incomplete: "This workspace has more pages than can be searched here: some are missing.",
  empty: "Pages you open and your favourites are listed here. Type to find any page.",
} as const satisfies Record<Exclude<Note, "nothing">, string>;

/** What the lines are made of. */
export interface Said {
  note: Note | null;
  textNote: TextNote | null;
  /** What is looked for, or the name that the filter being typed has so far. */
  words: string;
  /** How many filters are chosen. */
  chips: number;
  /** The filter that is being typed, with whether the list it chooses from is there. */
  picking: { kind: PickerKind; list: ListState; offered: number } | null;
  /** The kinds of written filters whose lists are still on their way. */
  pending: readonly PickerKind[];
  unread: readonly Unread[];
  readAs: readonly ReadAs[];
  /** What is listed below everything else, for what it means. */
  near: NearRows;
  /** What the server says of the words, or `null` while it has not answered. */
  query: QueryRead | null;
  /** The server looked in titles alone: a word that it did not find can stand in a text. */
  titlesOnly: boolean;
  /** The server has not read all pages yet: one of those can have what it did not find. */
  building: boolean;
}

/** Why a filter that is being typed offers nothing, or `null` when it offers something. */
function nothingOffered({ picking, words, note }: Said): string | null {
  if (picking === null || picking.offered > 0) return null;
  const [one, many] = things[picking.kind];
  if (picking.list === "loading") return `Loading the ${many}…`;
  if (picking.list === "unavailable") return `The ${many} could not be loaded.`;
  // Once the typing has rested, like every "nothing found".
  if (note !== "nothing") return null;
  if (one === "time") return `“${words}” says no time. Try ${RANGES_UNDERSTOOD}.`;
  return words === "" ? `This workspace has no ${many} yet.` : `No ${one} called “${words}”.`;
}

/**
 * That nothing was found, in the words that are true of it. After a failure nobody looked, and
 * nothing is said here: the failure says it. While the server is still reading, "so far".
 */
function nothingFound({ textNote, chips, words, near }: Said): string | null {
  if (textNote !== null && textNote.note in failures) return null;
  if (textNote?.note === "building") return "Nothing found so far.";
  // The same before and after similar pages are there: what stands below it is a button.
  if (chips > 0) {
    return words === ""
      ? "Nothing found with these filters."
      : `No page with these filters has “${words}”.`;
  }
  // There is something to read all the same, and why it is there has to be said.
  return near.rows.length > 0
    ? `No page has the words “${words}”.`
    : `Nothing found for “${words}”.`;
}

function aboutText(note: TextNote): string {
  switch (note.note) {
    case "searching":
      return "Looking in the text of pages…";
    case "building":
      return "The server is still reading the text of pages: something may be missing.";
    case "more_failed":
      return "More results could not be loaded. Choose “More results” to try again.";
    case "refused":
    case "unreachable":
    case "too_broad":
      return failures[note.note];
  }
}

/** A written filter that is no filter: that it is searched as words, why, and what would be one. */
function notUnderstood({ kind, typed, why }: Unread): string {
  const [one, many] = things[kind];
  const written = `“${kind}:${typed}”`;
  switch (why) {
    case "none":
      return `No ${one} called “${typed}”, so ${written} is searched as words. Put a name of several words in quotes, or pick it from the list.`;
    case "several":
      return `More than one ${one} has “${typed}” in its name, so ${written} is searched as words. Write more of the name, or pick it from the list.`;
    case "unavailable":
      return `The ${many} could not be loaded, so ${written} is searched as words.`;
    case "no_days":
      return `${written} says no time, and is searched as words. Try ${RANGES_UNDERSTOOD}.`;
  }
}

/** "bugdet" was read as "budget": said once for the answer, so nobody wonders why a page is there. */
const readAsWords = (read: readonly ReadAs[]) =>
  read
    .map(({ typed, words }) => `“${typed}” as ${words.map((word) => `“${word}”`).join(" or ")}`)
    .join(", ");

const quoted = (words: readonly string[]) => words.map((word) => `“${word}”`).join(", ");

/**
 * What the server left out of the text, or did not find. A word that it read as another one is in
 * the line about that.
 */
function aboutWords({ query, readAs, note, titlesOnly, building }: Said): string[] {
  if (query === null) return [];
  const read = new Set(readAs.map(({ typed }) => typed.toLowerCase()));
  const lacking = query.not_found.filter((word) => !read.has(word.toLowerCase()));
  const lines: string[] = [];
  // That nothing was found says this as well.
  if (lacking.length > 0 && note !== "nothing") {
    const where = titlesOnly ? "No title" : "No page";
    lines.push(`${where} has ${quoted(lacking)}${building ? " so far" : ""}.`);
  }
  if (query.excluded.length > 0) {
    lines.push(`Pages with ${quoted(query.excluded)} are left out, for the dash before it.`);
  }
  return lines;
}

/** The lines under the list, top to bottom. Each is true of what is on screen. */
export function linesOf(said: Said): string[] {
  const { note, textNote, picking, pending, unread, readAs } = said;
  const lines: (string | null)[] = [];
  if (picking !== null) lines.push(nothingOffered(said));
  else if (note === "nothing") lines.push(nothingFound(said));
  else if (note !== null) lines.push(notes[note]);
  for (const kind of new Set(pending)) lines.push(`Loading the ${things[kind][1]}…`);
  if (textNote !== null) lines.push(aboutText(textNote));
  if (readAs.length > 0) lines.push(`Read ${readAsWords(readAs)}.`);
  lines.push(...aboutWords(said));
  for (const one of unread) lines.push(notUnderstood(one));
  // Last, because it comes last.
  if (said.near.building) {
    lines.push("The server is still learning what pages mean: similar ones may be missing.");
  }
  return lines.flatMap((line) => (line === null ? [] : [line]));
}

/**
 * What a screen reader is told: how much was found, then the same lines as the screen shows, and
 * what the arrow keys offer when no row is selected to say it.
 */
export function heardOf(rows: readonly Row[], lines: readonly string[], offer: string | null) {
  const found = described(rows);
  const hint = offer === null ? [] : [`Arrow down for: ${offer}`];
  const rest = [...lines, ...hint].join(" ");
  if (found === "") return rest;
  return rest === "" ? found : `${found}. ${rest}`;
}
