/**
 * What the page asks of the worker that reads formulas, and what that answers: elements as data, never markup. The
 * library that reads a formula is in the worker and nowhere else.
 */

export interface Wanted {
  source: string;
  /** On a line of its own: its signs are larger, and its limits stand above and below them. */
  isDisplay: boolean;
}

/** A piece of what a formula is drawn as: its characters, or an element of MathML. */
export type Piece = string | Part;

export interface Part {
  tag: string;
  attributes: [name: string, value: string][];
  /** Properties of CSS. */
  style: [name: string, value: string][];
  children: Piece[];
}

export type Answer =
  | { is: "read"; pieces: Piece[] }
  /** Somebody has to change the source. */
  | { is: "mistaken"; words: string };
