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

/** The kinds of filters that name something: a page, a space, a tag or a person. */
type Naming = Exclude<PickerKind, "edited" | "created">;

/** What a name means among the things of its kind, and the filter it is when it means one. */
interface Meant {
  found: Match<unknown>["found"];
  /** It is the whole name of the one thing, and not a part of it. */
  whole: boolean;
  chip: Chip | null;
}

function meant(kind: Naming, name: string, lookup: Lookup): Meant {
  const of = <Id>(match: Match<Id>, make: (named: Named<Id>) => Chip): Meant =>
    match.found === "one"
      ? { found: "one", whole: match.whole, chip: make(match.named) }
      : { found: match.found, whole: false, chip: null };
  switch (kind) {
    case "in":
      return of(lookup.page(name), chips.below);
    case "space":
      return of(lookup.space(name), chips.space);
    case "tag":
      return of(lookup.tag(name), chips.tag);
    case "by":
      return of(lookup.person(name), chips.by);
  }
}

/** A filter of this kind and value, or why it is none, or none yet. */
function read(kind: PickerKind, value: string, lookup: Lookup): Chip | Unread["why"] | "loading" {
  if (kind === "edited" || kind === "created") {
    const within = lookup.days(value);
    return within === null ? "no_days" : chips[kind](within);
  }
  const { found, chip } = meant(kind, value, lookup);
  return chip ?? (found === "one" ? "none" : found);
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

/** A piece that is nothing but words: no filter, nothing in quotes, no word to leave out. */
const isPlain = (piece: string) =>
  named(piece) === null && !piece.includes('"') && !piece.startsWith("-");

/**
 * Cuts the filter that the caret is in at the caret: what stands after it is the next word, and
 * not the end of the filter's value. In the name of a filter, and inside quotes, nothing is cut.
 */
function cutAtCaret(pieces: readonly string[], caret: number): string[] {
  let at = 0;
  return pieces.flatMap((piece) => {
    const into = caret - at;
    at += piece.length;
    const filter = named(piece);
    const inValue = into > piece.indexOf(":") && into < piece.length;
    if (filter === null || filter.name === "title" || !inValue) return [piece];
    return filter.value.startsWith('"') ? [piece] : [piece.slice(0, into), piece.slice(into)];
  });
}

/** The kinds whose names are often several words. A page is picked from the list, or quoted. */
const wordy = {
  in: false,
  space: true,
  tag: true,
  by: true,
  edited: false,
  created: false,
} as const;
/** How many words after a filter are tried as the rest of a name. */
const MOST_WORDS = 4;

/** The filter at `nth`, and where it begins. */
interface Begun {
  pieces: readonly string[];
  nth: number;
  at: number;
  kind: Naming;
  value: string;
}

/** What a filter spells with the plain words after it, one more piece at a time. */
interface Spelled {
  /** The value with the words so far, each run of white space as one space. */
  typed: string;
  /** How many pieces that is, the filter included. */
  count: number;
  /** Where the last of them ends in the text. */
  end: number;
  /** The last of them is a word, and no white space. */
  word: boolean;
}

function spelled({ pieces, nth, at, value }: Begun): Spelled[] {
  const runs: Spelled[] = [];
  let end = at + (pieces[nth]?.length ?? 0);
  let typed = value;
  for (let next = nth + 1; next < pieces.length; next += 1) {
    const piece = pieces[next] ?? "";
    const word = piece.trim() !== "";
    if (word && !isPlain(piece)) break;
    end += piece.length;
    typed += word ? piece : " ";
    runs.push({ typed, count: next - nth + 1, end, word });
  }
  return runs;
}

/**
 * A name of several words, written without quotes: `tag:to do`. The words after the filter belong
 * to it while they go on spelling a name, and they leave the text with it.
 *
 * - With the caret after them, and something still called so, the filter is being typed: the
 *   list offers what it can become, and nothing of it is searched as words.
 * - Otherwise the longest run of words that completes a whole name is the filter.
 *
 * `null` when the filter is its first word alone. `count` says how many pieces it takes.
 */
function further(begun: Begun, caret: number, lookup: Lookup): { is: Piece; count: number } | null {
  const { kind } = begun;
  const runs = spelled(begun);
  const here = runs.find(({ end }) => end === caret);
  const found = here === undefined ? "none" : meant(kind, here.typed, lookup).found;
  if (here !== undefined && (found === "one" || found === "several")) {
    return { is: { is: "open", kind, typed: here.typed }, count: here.count };
  }
  const words = runs.filter(({ word }) => word).slice(0, MOST_WORDS);
  for (const { typed, count } of words.reverse()) {
    const { whole, chip } = meant(kind, typed, lookup);
    if (whole && chip !== null) return { is: { is: "chip", chip, left: "" }, count };
  }
  return null;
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

/** The piece at `nth` with the words after it that belong to it, and how many pieces that is. */
function readSpan(
  begun: Omit<Begun, "kind" | "value">,
  where: Where,
  caret: number,
  lookup: Lookup,
) {
  const piece = begun.pieces[begun.nth] ?? "";
  if (piece.trim() === "") return { is: { is: "text" } as const, count: 1 };
  const is = readPiece(piece, where, lookup);
  const filter = named(piece);
  // A filter that is being typed is its own piece, and so is one in quotes.
  const alone = is.is === "open" || filter === null || filter.value.startsWith('"');
  if (alone || filter.name === "title" || !wordy[filter.name]) return { is, count: 1 };
  if (filter.name === "edited" || filter.name === "created") return { is, count: 1 };
  const more = further({ ...begun, kind: filter.name, value: filter.value }, caret, lookup);
  return more ?? { is, count: 1 };
}

/**
 * Reads the filters out of what somebody typed, with the caret at `caret`.
 *
 * - `name:value` is a filter when the name is one of `shorthandNames` and the value means one
 *   thing: a tag, a space, a person or a page by its name, or by a part of it that nothing else
 *   has, or days. It leaves the text. Anything else stays text, word for word, and `unread` says
 *   why it was no filter.
 * - The filter the caret is at the end of is still being typed: it is `open`, and stays where it
 *   is. Its value ends at the caret. A value in quotes that are closed is finished.
 * - A name of several words can be written without quotes: see `further`.
 * - `title:` asks for titles only, and what follows the colon stays text.
 * - Quoted words and `-word` are the server's to read, and stay as they are.
 */
export function parseShorthand(text: string, lookup: Lookup, caret = text.length): Shorthand {
  const pieces = cutAtCaret(text.match(PIECES) ?? [], caret);
  const read: Reading = { chips: [], unread: [], pending: [] };
  let [box, words] = ["", ""];
  let open: OpenFilter | null = null;
  let at = 0;
  let moved: number | null = null;
  /** After a piece that was taken out, the white space that followed it goes too. */
  let taken = false;

  for (let nth = 0; nth < pieces.length; nth += 1) {
    const first = pieces[nth] ?? "";
    const where = { typing: caret > at && caret <= at + first.length, first: words.trim() === "" };
    const { is, count } = readSpan({ pieces, nth, at }, where, caret, lookup);
    const piece = pieces.slice(nth, nth + count).join("");
    const end = at + piece.length;
    const dropped: boolean = piece.trim() === "" && taken;
    const left: string = dropped ? "" : keep(piece, is, read);
    taken = !dropped && is.is === "chip" && left === "";
    if (moved === null && caret <= end) moved = box.length + within(caret - at, piece, left);
    if (is.is === "open") open = { kind: is.kind, typed: is.typed, raw: piece, at: box.length };
    else words += left;
    box += left;
    at = end;
    nth += count - 1;
  }

  const { chips: found, unread, pending } = read;
  const unique = found.filter(
    (chip, nth) => found.findIndex(({ key }) => key === chip.key) === nth,
  );
  return { box, text: words, chips: unique, open, unread, pending, caret: moved ?? box.length };
}
