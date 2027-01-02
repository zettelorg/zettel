/**
 * **The list of what a formula is drawn with, beside the library.** What the list of `allowed.ts`
 * leaves out is one of these, each for its reason: `library.test.ts` draws every command, and `tooling/formulas.test.ts` reads
 * the sources. Whatever else is left out would be a formula
 * that somebody sees without a part of it, and nobody is told.
 */
export const REFUSED: Record<string, string> = {
  "tag semantics": "It would hold the source a second time. The library is not asked for it.",
  "tag annotation": "As above.",
  "tag maction": "A tip or a switch, which no command makes.",
  "attribute actiontype": "As above.",
  "attribute encoding": "Of the source that is not asked for.",
  "attribute xmlns": "Elements are made in their namespace.",
  "attribute href": "No formula leads anywhere.",
  "attribute id": "No formula has a name of its own.",
  "attribute title": "Only the formula itself has one, with what is wrong in it.",
  "class temml-error": "Of a mistake that is drawn. Here it is said.",
  "style white-space": "As above.",
  "style font":
    "No style of an element, but of what the library knows while it draws a diagram (`CD`), and puts on it by mistake.",
  "style font-shape": "As above.",
  "style font-size": "As above.",
  "style level": "As above.",
  "style max-size": "As above.",
  "style strict": "As above.",
};
