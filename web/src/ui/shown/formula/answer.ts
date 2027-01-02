// Its own source, without the two packages that the built file has in it: chemistry and physics.
import temml from "temml/temml.js";

import { allowed, TooMuch } from "./allowed";
import type { Answer, Wanted } from "./protocol";

/**
 * Reads a formula. **It runs in the worker (`worker.ts`) and nowhere else:** a formula can define words that stand for
 * more words, and a page whose thread read one that is made to take long would take no key meanwhile.
 */

/** How often a word of its own can stand for others. */
const MOST_WORDS = 300;
/** The largest width and height that it can ask for, in `em`. What is drawn is cut at its edge besides. */
const LARGEST: [width: number, height: number] = [30, 15];

const TOO_MUCH = "This formula is too large to be drawn.";

/** The library's own words, in one line and without the lines that it draws under letters. */
function inWords(error: unknown): string {
  if (!(error instanceof Error) || error.name !== "ParseError") return TOO_MUCH;
  const words = error.message.replaceAll("\u0332", "").replaceAll(/\s+/g, " ").trim();
  return words.length > 200 ? `${words.slice(0, 200)}…` : words;
}

/** What a formula is drawn as, or what is wrong with it. It never fails. */
export function answer({ source, isDisplay }: Wanted): Answer {
  try {
    const tree: unknown = temml.__renderToMathMLTree(source, {
      displayMode: isDisplay,
      throwOnError: true,
      // No links, no pictures, and no names of its own.
      trust: false,
      maxExpand: MOST_WORDS,
      maxSize: LARGEST,
    });
    return { is: "read", pieces: allowed(tree) };
  } catch (error) {
    return { is: "mistaken", words: error instanceof TooMuch ? TOO_MUCH : inWords(error) };
  }
}
