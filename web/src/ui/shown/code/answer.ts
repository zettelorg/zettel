import type { Answer, Wanted } from "./protocol";
import { tokenize } from "./tokenizer";

/**
 * Code of more pieces than this stays as it was typed where it is only read. Every piece is an
 * element of the page, which only the page's thread can make: twenty thousand of them, as code of
 * the longest length can be made to have, keep it for the better part of a second. Code that was
 * not made for that has under two thousand at that length.
 */
export const MOST_PIECES = 4_000;

/**
 * What the worker makes of code. Some code keeps a grammar busy for seconds, which is why a page
 * that only shows code never reads it in its own thread (`colours.ts`).
 */
export function answer({ grammar, code }: Wanted): Answer {
  try {
    const pieces = tokenize(grammar, code);
    return pieces.length > MOST_PIECES ? "many" : pieces;
  } catch {
    // Code that a grammar cannot read is shown as it was typed.
    return "unread";
  }
}
