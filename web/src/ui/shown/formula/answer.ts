// Its own source, without the two packages that the built file has in it: chemistry and physics.
import temml from "temml/temml.js";

import { allowed, LONGEST, TooMuch } from "./allowed";
import type { Answer, Wanted } from "./protocol";

/**
 * Reads a formula. **It runs in the worker (`worker.ts`) and nowhere else:** a formula can define words that stand for
 * more words, and a page whose thread read one that is made to take long would take no key meanwhile.
 */

/** How often a word of its own can stand for others. */
const MOST_WORDS = 300;
/** The longest length that it can ask for: in `em` where the unit goes by the font, and in `pt` for all others. */
const LARGEST: [byFont: number, others: number] = [LONGEST.em, LONGEST.pt];

const TOO_MUCH = "This formula is too large to be drawn.";

/** The library's own words, in one line and without the lines that it draws under letters. */
function inWords(error: unknown): string {
  if (!(error instanceof Error) || error.name !== "ParseError") return TOO_MUCH;
  const words = error.message.replaceAll("\u0332", "").replaceAll(/\s+/g, " ").trim();
  return words.length > 200 ? `${words.slice(0, 200)}…` : words;
}

/** What the library makes of a source. Throws its `ParseError` for one with a mistake. */
export const treeOf = ({ source, isDisplay }: Wanted): unknown =>
  temml.__renderToMathMLTree(source, {
    displayMode: isDisplay,
    // In a line it goes on in the next one behind a sign such as + or =, where there is no room for all of it.
    wrap: isDisplay ? "none" : "tex",
    throwOnError: true,
    // No links, no pictures, and no names of its own.
    trust: false,
    maxExpand: MOST_WORDS,
    maxSize: LARGEST,
  });

/** What a formula is drawn as, or what is wrong with it. It never fails. */
export function answer(wanted: Wanted): Answer {
  try {
    return { is: "read", pieces: allowed(treeOf(wanted)) };
  } catch (error) {
    return { is: "mistaken", words: error instanceof TooMuch ? TOO_MUCH : inWords(error) };
  }
}
