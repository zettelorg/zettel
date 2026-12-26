import type { PageId, SpaceId, TagId, UserId } from "@/api/types";

import { readRange } from "./dates";
import { chips, type Chip, type Named } from "./filters";

/**
 * Filters written into the text: `tag:recipes`, `by:ana`, `in:"Project X"`, `edited:week`. This is
 * the only place that reads them. The server gets filters, and the text that is left.
 */

/** What can stand before the colon. */
export const shorthandNames = ["in", "space", "tag", "by", "edited", "created", "title"] as const;
export type ShorthandName = (typeof shorthandNames)[number];

/** The names that are followed by one of a list: of pages, spaces, tags, people, or days. */
export type PickerKind = Exclude<ShorthandName, "title">;

/** Who and what a name after a colon can mean. Each answers `null` for a name it does not know. */
export interface Lookup {
  page: (title: string) => Named<PageId> | null;
  space: (name: string) => Named<SpaceId> | null;
  tag: (name: string) => Named<TagId> | null;
  person: (name: string) => Named<UserId> | null;
}

/** A filter that is being typed: its name, and what was typed after the colon so far. */
export interface OpenFilter {
  kind: PickerKind;
  typed: string;
  /** The piece of the text it is, as it was typed. */
  raw: string;
}

export interface Shorthand {
  /** What is left to look for, as it was typed. */
  text: string;
  /** The filters that were written out in full, in their order, each once. */
  chips: readonly Chip[];
  /** The filter at the end of the text that is not finished yet, to offer a list for. */
  open: OpenFilter | null;
}

/** The chip for a name and its value, or `null` when the value means nothing. */
function chipFor(kind: PickerKind, value: string, lookup: Lookup): Chip | null {
  const named = <Id>(found: Named<Id> | null, chip: (named: Named<Id>) => Chip) =>
    found === null ? null : chip(found);
  switch (kind) {
    case "in":
      return named(lookup.page(value), chips.below);
    case "space":
      return named(lookup.space(value), chips.space);
    case "tag":
      return named(lookup.tag(value), chips.tag);
    case "by":
      return named(lookup.person(value), chips.by);
    case "edited":
    case "created": {
      const within = readRange(value);
      return within === null ? null : chips[kind](within);
    }
  }
}

/** A piece of the text: white space, or something between it. A quoted part is one piece. */
const PIECES = /\s+|[^\s"]+(?:"[^"]*"?)?|"[^"]*"?/g;

/** `name:value` with a name that is known. The value keeps its quotes. */
function readPiece(piece: string): { name: ShorthandName; value: string } | null {
  const colon = piece.indexOf(":");
  const typed = piece.slice(0, colon).toLowerCase();
  const name = shorthandNames.find((known) => known === typed);
  return colon > 0 && name !== undefined ? { name, value: piece.slice(colon + 1) } : null;
}

/** A value without the quotes around it, and whether the quotes were closed. */
function unquoted(value: string): { value: string; closed: boolean } {
  if (!value.startsWith('"')) return { value, closed: false };
  const closed = value.length > 1 && value.endsWith('"');
  return { value: value.slice(1, closed ? -1 : undefined), closed };
}

/** What a piece of the text is: words to look for, a filter, or one that is being typed. */
type Piece =
  | { is: "text" }
  /** A filter, and what of the piece stays text: after `title:` its value does. */
  | { is: "chip"; chip: Chip; left: string }
  | { is: "open"; open: OpenFilter };

/** Reads one piece. `last` says that nothing follows it, so it may still be typed. */
function readFilter(piece: string, last: boolean, lookup: Lookup): Piece {
  const read = readPiece(piece);
  if (read === null) return { is: "text" };
  if (read.name === "title") return { is: "chip", chip: chips.titleOnly(), left: read.value };
  const { value, closed } = unquoted(read.value);
  if (last && !closed) return { is: "open", open: { kind: read.name, typed: value, raw: piece } };
  const chip = chipFor(read.name, value, lookup);
  return chip === null ? { is: "text" } : { is: "chip", chip, left: "" };
}

/**
 * Reads the filters out of what somebody typed.
 *
 * - `name:value` is a filter when the name is one of `shorthandNames` and the value means
 *   something: a tag, a space, a person or a page that `lookup` knows, or days. Anything else stays
 *   text, word for word.
 * - The last piece, while nothing follows it, is still being typed: it is `open`, and no text.
 *   A value in quotes that are closed is finished.
 * - `title:` asks for titles only, and what follows the colon stays text.
 * - Quoted words and `-word` are the server's to read, and stay as they are.
 */
export function parseShorthand(text: string, lookup: Lookup): Shorthand {
  const pieces = text.match(PIECES) ?? [];
  const found: Chip[] = [];
  const kept: string[] = [];
  let open: OpenFilter | null = null;
  /** After a piece that was taken out, the white space that followed it goes too. */
  let taken = false;

  pieces.forEach((piece, at) => {
    const space = piece.trim() === "";
    if (!(space && taken)) taken = false;
    else {
      taken = false;
      return;
    }
    const read: Piece = space
      ? { is: "text" }
      : readFilter(piece, at === pieces.length - 1, lookup);
    if (read.is === "text") kept.push(piece);
    else if (read.is === "open") open = read.open;
    else {
      found.push(read.chip);
      kept.push(read.left);
      taken = read.left === "";
    }
  });

  const unique = found.filter((chip, at) => found.findIndex(({ key }) => key === chip.key) === at);
  return { text: kept.join(""), chips: unique, open };
}
