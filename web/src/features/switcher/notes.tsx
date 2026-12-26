import type { ReactNode } from "react";

import type { ReadAs } from "@/api/types";
import type { PickerKind } from "@/features/search";

import type { Note, SwitcherView, TextNote } from "./view";

/** What a list of choices holds, for the line that says it holds none. */
const things = {
  in: "page",
  space: "space",
  tag: "tag",
  by: "person",
  edited: "time",
  created: "time",
} as const satisfies Record<PickerKind, string>;

const notes = {
  nothing: (words) => `Nothing found for “${words}”.`,
  reading: () => "Reading the titles of this workspace…",
  unavailable: () =>
    "Titles cannot be searched in this browser. Recent pages, favourites and the text of pages still work.",
  incomplete: () => "This workspace has more pages than can be searched here: some are missing.",
  empty: () => "Pages you open and your favourites are listed here. Type to find any page.",
} as const satisfies Record<Note, (words: string) => string>;

const textNotes = {
  searching: () => "Looking in the text of pages…",
  building: ({ percent }) =>
    `The server has read ${percent}% of this workspace's pages so far. Something may be missing below.`,
  unreachable: () => "The text of pages was not searched: the server did not answer.",
  refused: () => "The text of pages cannot be searched right now. Try again in a moment.",
} as const satisfies {
  [Kind in TextNote["note"]]: (note: Extract<TextNote, { note: Kind }>) => string;
};

/** The words of a line about the search in the text of pages. */
function textWords(note: TextNote): string {
  switch (note.note) {
    case "searching":
      return textNotes.searching();
    case "building":
      return textNotes.building(note);
    case "unreachable":
      return textNotes.unreachable();
    case "refused":
      return textNotes.refused();
  }
}

/** "bugdet" was read as "budget": said once for the answer, so nobody wonders why a page is there. */
const readAsWords = (read: readonly ReadAs[]) =>
  read
    .map(({ typed, words }) => `“${typed}” as ${words.map((word) => `“${word}”`).join(" or ")}`)
    .join(", ");

export interface NotesProps {
  view: Pick<SwitcherView, "note" | "textNote" | "picking" | "chips">;
  /** What was typed to look for, without filters. */
  words: string;
  /** How the server read words that it did not find as they were typed. */
  readAs: readonly ReadAs[];
  onDropFilters: () => void;
}

/**
 * The lines under the list: why nothing is listed, and what is not searched, or not yet. Each is
 * true of what is on screen, so that nobody takes a list for more than it is. `null` when there is
 * nothing to say.
 */
export function notesFor({ view, words, readAs, onDropFilters }: NotesProps): ReactNode {
  const { note, textNote, picking, chips } = view;
  const lines: string[] = [];
  if (note === "nothing" && picking !== null)
    lines.push(`No ${things[picking]} called “${words}”.`);
  else if (note === "nothing" && chips.length > 0) lines.push("Nothing found with these filters.");
  else if (note !== null) lines.push(notes[note](words));
  if (textNote !== null) lines.push(textWords(textNote));
  if (readAs.length > 0) lines.push(`Read ${readAsWords(readAs)}.`);
  if (lines.length === 0) return null;
  return (
    <>
      {lines.map((line) => (
        <p key={line}>{line}</p>
      ))}
      {note === "nothing" && picking === null && chips.length > 0 && (
        <button
          type="button"
          className="mt-1 rounded-xs font-medium text-accent-text underline-offset-[3px] hover:underline focus-visible:outline-2 focus-visible:outline-accent-text"
          onClick={onDropFilters}
        >
          Search without filters
        </button>
      )}
    </>
  );
}
