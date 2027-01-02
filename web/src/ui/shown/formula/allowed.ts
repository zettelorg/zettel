import type { Part, Piece } from "./protocol";

/**
 * What a formula can be drawn with, and nothing else. The library writes what it knows, and is told to trust no formula,
 * which keeps links, pictures and names of its own out of it. This is the list that holds also where it errs: what is not
 * on it is left out, and its characters stay. None of these elements runs, loads or leads anywhere.
 */
const TAGS = new Set(
  (
    "math mrow mi mn mo ms mtext mspace mfrac msqrt mroot msub msup msubsup munder mover munderover mmultiscripts " +
    "mprescripts none mtable mtr mtd mpadded mphantom mstyle merror menclose"
  ).split(" "),
);

const ATTRIBUTES = new Set(
  (
    "accent accentunder columnalign columnspan depth display displaystyle fence form height largeop linebreak " +
    "linethickness lspace mathsize mathvariant maxsize minsize movablelimits notation rowspacing rowspan rspace " +
    "scriptlevel separator stretchy symmetric voffset width"
  ).split(" "),
);

const STYLES = new Set(
  (
    "background-color border border-bottom border-left border-right border-top bottom color display font-style " +
    "font-weight height justify-content left margin-left math-depth padding padding-bottom padding-left padding-right " +
    "padding-top position right text-align transform width"
  ).split(" "),
);

/** The names of the library's own stylesheet. A formula names none of its own. */
const CLASS =
  /^(?:tml|wbk|chr|ff)-[a-z0-9-]+$|^(?:upstrike|downstrike|sout|menclose|circle-pad|actuarial)$|^(?:longdiv|phasor)-[a-z]+$/;

/** Lengths, colours and words: nothing that names an address. */
const VALUE = /^(?!.*(?:url|var|attr|image))[-#\w\s.%,()+]{1,80}$/i;

/** The most elements and pieces of text in one formula. A page of a book has some hundred. */
export const MAX_PIECES = 4_000;
/** How deep they stand in each other. */
const MAX_DEEP = 60;

/** More than a formula can be drawn with. */
export class TooMuch extends Error {}

const fieldsOf = (value: unknown): Map<string, unknown> =>
  new Map<string, unknown>(
    typeof value === "object" && value !== null ? Object.entries(value) : [],
  );

const hyphenated = (name: string): string =>
  name.replaceAll(/[A-Z]/g, (letter) => `-${letter.toLowerCase()}`);

function kept(values: unknown, known: ReadonlySet<string>): [string, string][] {
  return [...fieldsOf(values)].flatMap(([name, value]): [string, string][] => {
    const text = typeof value === "number" || typeof value === "boolean" ? String(value) : value;
    const named = known === STYLES ? hyphenated(name) : name;
    return known.has(named) && typeof text === "string" && VALUE.test(text) ? [[named, text]] : [];
  });
}

const named = (classes: readonly string[]): [string, string][] =>
  classes.length === 0 ? [] : [["class", classes.join(" ")]];

/** Goes through what the library has made, and counts as it goes. */
class Reading {
  private count = 0;

  pieces(nodes: unknown, deep: number): Piece[] {
    const all: unknown[] = Array.isArray(nodes) ? nodes : [];
    return all.flatMap((node) => this.piece(node, deep));
  }

  private piece(node: unknown, deep: number): Piece[] {
    this.count += 1;
    if (this.count > MAX_PIECES || deep > MAX_DEEP) throw new TooMuch();
    const fields = fieldsOf(node);
    const [text, tag] = [fields.get("text"), fields.get("type")];
    if (typeof text === "string") return [text];
    const children = this.pieces(fields.get("children"), deep + 1);
    if (typeof tag !== "string" || !TAGS.has(tag)) return children;
    return [this.part(tag, fields, children)];
  }

  private part(tag: string, fields: Map<string, unknown>, children: Piece[]): Part {
    const names = fields.get("classes");
    const all: unknown[] = Array.isArray(names) ? names : [];
    const classes = all
      .filter((name) => typeof name === "string")
      .filter((name) => CLASS.test(name));
    return {
      tag,
      attributes: [...kept(fields.get("attributes"), ATTRIBUTES), ...named(classes)],
      style: kept(fields.get("style"), STYLES),
      children,
    };
  }
}

/** What is allowed of a tree of the library. Throws `TooMuch` for one that is too large. */
export const allowed = (tree: unknown): Piece[] => new Reading().pieces([tree], 0);
