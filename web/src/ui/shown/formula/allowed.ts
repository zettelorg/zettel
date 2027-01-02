import type { Part, Piece } from "./protocol";

/**
 * What a formula can be drawn with, and nothing else. The library writes what it knows, and is told to trust no formula,
 * which keeps links, pictures and names of its own out of it. This is the list that holds also where it errs: what is not
 * on it is left out, and its characters stay. None of these elements runs, loads or leads anywhere.
 *
 * `library.test.ts` draws every command of the library and `tooling/formulas.test.ts` reads its sources: what is left out
 * is on one list, with the reason. A new version of the library that draws with something else fails it.
 */
export const TAGS: ReadonlySet<string> = new Set(
  (
    "math mrow mi mn mo ms mtext mspace mfrac msqrt mroot msub msup msubsup munder mover munderover mmultiscripts " +
    "mprescripts none mtable mtr mtd mpadded mphantom mstyle merror menclose"
  ).split(" "),
);

export const ATTRIBUTES: ReadonlySet<string> = new Set(
  (
    "accent accentunder columnalign columnspan depth display displaystyle fence form height largeop linebreak " +
    "linethickness lspace mathbackground mathcolor mathsize mathvariant maxsize minsize movablelimits notation " +
    "rowspacing rowspan rspace scriptlevel separator stretchy symmetric voffset width"
  ).split(" "),
);

export const STYLES: ReadonlySet<string> = new Set(
  (
    "background-color border border-bottom border-left border-right border-top bottom color display font-family font-style " +
    "font-weight height justify-content left margin-left math-depth padding padding-bottom padding-left padding-right " +
    "padding-top position right text-align transform width"
  ).split(" "),
);

/** The names of the library's own stylesheet. A formula names none of its own. */
export const CLASS =
  /^(?:tml|wbk|chr|ff)-[a-z0-9-]+$|^(?:upstrike|downstrike|sout|menclose|circle-pad|textcircle|special-fraction|actuarial|mathcal|mathscr)$|^(?:longdiv|phasor)-[a-z]+$/;

/** Lengths, colours, words and the names of fonts: nothing that names an address. */
const VALUE = /^(?!.*(?:url|var|attr|image))[-#\w\s.%,()+']{1,80}$/i;

/** The longest length of each unit. The library has a limit of its own, which some units get around. */
export const LONGEST = { em: 30, ex: 60, pt: 360, px: 480, mm: 127, cm: 12.7, in: 5 } as const;

/** The most elements and pieces of text in one formula. A page of a book has some hundred. */
export const MAX_PIECES = 4_000;
/** How deep they stand in each other. */
const MAX_DEEP = 60;

/** More than a formula can be drawn with. */
export class TooMuch extends Error {}

/** Hears what was left out: an element, an attribute with its value, a style or the name of a class. */
export type Tell = (kind: "attribute" | "class" | "style" | "tag", what: string) => void;

const fieldsOf = (value: unknown): Map<string, unknown> =>
  new Map<string, unknown>(
    typeof value === "object" && value !== null ? Object.entries(value) : [],
  );

const hyphenated = (name: string): string =>
  name.replaceAll(/[A-Z]/g, (letter) => `-${letter.toLowerCase()}`);

const LIMITS: ReadonlyMap<string, number> = new Map(Object.entries(LONGEST));

/** The value with no length in it that is longer than one may be. */
const shortened = (value: string): string =>
  value.replaceAll(/(\d*\.?\d+)([a-z]{2})\b/g, (length, number: string, unit: string) => {
    const most = LIMITS.get(unit) ?? Infinity;
    return Number(number) > most ? `${most}${unit}` : length;
  });

const wordOf = (value: unknown): string | null => {
  if (typeof value === "number" || typeof value === "boolean") return String(value);
  return typeof value === "string" && value !== "" ? value : null;
};

/** What a `style` that is written as one text says, as the library does in a few places. */
const declared = (written: unknown): [string, string][] =>
  (typeof written === "string" ? written : "").split(";").flatMap((one): [string, string][] => {
    const [name, value, ...more] = one.split(":").map((part) => part.trim());
    return name && value && more.length === 0 ? [[name, value]] : [];
  });

/** Goes through what the library has made, and counts as it goes. */
class Reading {
  private readonly tell: Tell;
  private count = 0;

  constructor(tell: Tell) {
    this.tell = tell;
  }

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
    if (typeof tag === "string" && TAGS.has(tag)) return [this.part(tag, fields, children)];
    if (typeof tag === "string") this.tell("tag", tag);
    return children;
  }

  private part(tag: string, fields: Map<string, unknown>, children: Piece[]): Part {
    const attributes = fieldsOf(fields.get("attributes"));
    const styles = [...fieldsOf(fields.get("style"))].map(([name, value]): [string, unknown] => [
      hyphenated(name),
      value,
    ]);
    const written = declared(attributes.get("style"));
    attributes.delete("style");
    return {
      tag,
      attributes: [
        ...this.kept("attribute", attributes, ATTRIBUTES),
        ...this.named(fields.get("classes")),
      ],
      style: this.kept("style", [...styles, ...written], STYLES),
      children,
    };
  }

  private kept(
    kind: "attribute" | "style",
    values: Iterable<[string, unknown]>,
    known: ReadonlySet<string>,
  ): [string, string][] {
    return [...values].flatMap(([name, value]): [string, string][] => {
      const word = wordOf(value);
      if (word === null) return [];
      if (known.has(name) && VALUE.test(word)) return [[name, shortened(word)]];
      this.tell(kind, known.has(name) ? `${name}: ${word}` : name);
      return [];
    });
  }

  private named(names: unknown): [string, string][] {
    const all: unknown[] = Array.isArray(names) ? names : [];
    const classes = all
      .filter((name) => typeof name === "string")
      .filter((name) => {
        if (CLASS.test(name)) return true;
        this.tell("class", name);
        return false;
      });
    return classes.length === 0 ? [] : [["class", classes.join(" ")]];
  }
}

/** What is allowed of a tree of the library. Throws `TooMuch` for one that is too large. */
export const allowed = (tree: unknown, tell: Tell = () => undefined): Piece[] =>
  new Reading(tell).pieces([tree], 0);
