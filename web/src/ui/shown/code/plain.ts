import type { Answer } from "./protocol";
import { LONGEST_HIGHLIGHTED } from "./read";
import { languageOf } from "./languages";

/** Why code in a language that has colours has none. */
export type Plain = "long" | "slow" | "lost" | Extract<Answer, string>;

/** The same in words, for the line above the code. */
export const WHY_PLAIN: Record<Plain, string> = {
  long: `No colours: it is longer than ${LONGEST_HIGHLIGHTED.toLocaleString("en")} characters.`,
  slow: "No colours: it takes too long to read.",
  many: "No colours: it has too many parts to colour.",
  unread: "No colours: it could not be read.",
  lost: "No colours: what reads it could not be loaded.",
};

/** Whether code is not read because of its length alone. */
export const isTooLong = (language: unknown, length: number): boolean =>
  length > LONGEST_HIGHLIGHTED && typeof languageOf(language)?.grammar === "string";
