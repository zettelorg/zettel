import { chips, type Chip, type Match, type Named } from "./filters";
import type { Lookup, OpenFilter, PickerKind } from "./known";

/**
 * Filters written into the text: `tag:recipes`, `by:ana`, `in:"Project X"`, `edited:week`. This is
 * the only place that reads them. The server gets filters, and the text that is left.
 */

/** What can stand before the colon. */
export const shorthandNames = ["in", "space", "tag", "by", "edited", "created", "title"] as const;
export type ShorthandName = (typeof shorthandNames)[number];

/**
 * Why a filter that was written out is no filter, and stays words:
 * - `none`: nothing is called so;
 * - `several`: more than one thing has this in its name;
 * - `unavailable`: the list it would be in could not be had;
 * - `no_days`: it does not say when.
 */
export interface Unread {
  kind: PickerKind;
  typed: string;
  why: "none" | "several" | "unavailable" | "no_days";
}

export interface Shorthand {
  /** What the box holds: the text without the filters that were read. */
  box: string;
  /** What is left to look for: the box without the filter that is being typed. */
  text: string;
  /** The filters that were written out in full, in their order, each once. */
  chips: readonly Chip[];
  /** The filter that is being typed, where the caret is, to offer a list for. */
  open: OpenFilter | null;
  /** The filters that were written out and not understood. They are in the text, as words. */
  unread: readonly Unread[];
  /**
   * The kinds of filters that name something of a list which is still on its way. They are in the
   * text as they were typed, and nothing may be asked until the list is there: it is not known
   * what to ask.
   */
  pending: readonly PickerKind[];
  /** Where the caret is in the box, when it was at `caret` in what was typed. */
  caret: number;
}

/** A filter of this kind and value, or why it is none, or none yet. */
function read(kind: PickerKind, value: string, lookup: Lookup): Chip | Unread["why"] | "loading" {
  const chip = <Id>(found: Match<Id>, make: (named: Named<Id>) => Chip) =>
    found.found === "one" ? make(found.named) : found.found;
  switch (kind) {
    case "in":
      return chip(lookup.page(value), chips.below);
    case "space":
      return chip(lookup.space(value), chips.space);
    case "tag":
      return chip(lookup.tag(value), chips.tag);
    case "by":
      return chip(lookup.person(value), chips.by);
    case "edited":
    case "created": {
      const within = lookup.days(value);
      return within === null ? "no_days" : chips[kind](within);
    }
  }
}

/** A piece of the text: white space, or something between it. A quoted part is one piece. */
const PIECES = /\s+|[^\s"]+(?:"[^"]*"?)?|"[^"]*"?/g;

/** `name:value` with a name that is known. The value keeps its quotes. */
function named(piece: string): { name: ShorthandName; value: string } | null {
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

/** What a piece of the text is. */
type Piece =
  /** Words to look for. */
  | { is: "text" }
  /** A filter, and what of the piece stays text: after `title:` its value does. */
  | { is: "chip"; chip: Chip; left: string }
  /** A filter that is being typed. */
  | { is: "open"; kind: PickerKind; typed: string }
  | { is: "unread"; unread: Unread }
  | { is: "pending"; kind: PickerKind };

interface Where {
  /** The caret is in this piece, or at its end: it is being typed. */
  typing: boolean;
  /** Only white space stands before it. */
  first: boolean;
}

/** Reads one piece that is no white space. */
function readPiece(piece: string, { typing, first }: Where, lookup: Lookup): Piece {
  const filter = named(piece);
  if (filter === null) return { is: "text" };
  if (filter.name === "title") {
    // "the title: Dune" is a sentence. At the start, or with its word attached, it is a filter.
    const meant = filter.value !== "" || first;
    return meant ? { is: "chip", chip: chips.titleOnly(), left: filter.value } : { is: "text" };
  }
  const { value, closed } = unquoted(filter.value);
  const kind = filter.name;
  // With the caret after closed quotes it is finished. Anywhere else in it, it is being typed.
  if (typing && !(closed && value !== "")) return { is: "open", kind, typed: value };
  const found = read(kind, value, lookup);
  if (typeof found !== "string") return { is: "chip", chip: found, left: "" };
  if (found === "loading") return { is: "pending", kind };
  return { is: "unread", unread: { kind, typed: value, why: found } };
}

/** What was read so far. */
interface Reading {
  chips: Chip[];
  unread: Unread[];
  pending: PickerKind[];
}

/** Notes what a piece was, and answers with what of it stays in the box: all of it, or its end. */
function keep(piece: string, is: Piece, into: Reading): string {
  switch (is.is) {
    case "chip":
      into.chips.push(is.chip);
      return is.left;
    case "unread":
      into.unread.push(is.unread);
      return piece;
    case "pending":
      into.pending.push(is.kind);
      return piece;
    case "text":
    case "open":
      return piece;
  }
}

/** How far into what is left of a piece the caret is, when it was `into` the piece as typed. */
const within = (into: number, piece: string, left: string) =>
  Math.min(Math.max(into - (piece.length - left.length), 0), left.length);

/**
 * Reads the filters out of what somebody typed, with the caret at `caret`.
 *
 * - `name:value` is a filter when the name is one of `shorthandNames` and the value means one
 *   thing: a tag, a space, a person or a page by its name, or by a part of it that nothing else
 *   has, or days. It leaves the text. Anything else stays text, word for word, and `unread` says
 *   why it was no filter.
 * - The piece the caret is in is still being typed: it is `open`, and stays where it is.
 *   A value in quotes that are closed is finished.
 * - `title:` asks for titles only, and what follows the colon stays text.
 * - Quoted words and `-word` are the server's to read, and stay as they are.
 */
export function parseShorthand(text: string, lookup: Lookup, caret = text.length): Shorthand {
  const read: Reading = { chips: [], unread: [], pending: [] };
  let [box, words] = ["", ""];
  let open: OpenFilter | null = null;
  let at = 0;
  let moved: number | null = null;
  /** After a piece that was taken out, the white space that followed it goes too. */
  let taken = false;

  for (const piece of text.match(PIECES) ?? []) {
    const end = at + piece.length;
    const space = piece.trim() === "";
    const dropped: boolean = space && taken;
    const where = { typing: caret > at && caret <= end, first: words.trim() === "" };
    const is: Piece = space ? { is: "text" } : readPiece(piece, where, lookup);
    const left: string = dropped ? "" : keep(piece, is, read);
    taken = !dropped && is.is === "chip" && left === "";
    if (moved === null && caret <= end) moved = box.length + within(caret - at, piece, left);
    if (is.is === "open") open = { kind: is.kind, typed: is.typed, raw: piece, at: box.length };
    else words += left;
    box += left;
    at = end;
  }

  const { chips: found, unread, pending } = read;
  const unique = found.filter(
    (chip, nth) => found.findIndex(({ key }) => key === chip.key) === nth,
  );
  return { box, text: words, chips: unique, open, unread, pending, caret: moved ?? box.length };
}
