import type { Grammar } from "./languages";
import type { Token } from "./tokens";

/**
 * What a page that only shows code asks of the worker that reads it, and what that answers. What
 * comes back is data: where each piece is and which of a few kinds it is, never markup.
 */

/** Code to read, and the grammar that reads it. */
export interface Wanted {
  grammar: Grammar;
  code: string;
}

/**
 * The pieces that are drawn in a colour of their own, or why the code stays as it was typed: the grammar
 * gave up on it (`unread`), or it has more pieces than a page should have to draw (`many`).
 */
export type Answer = readonly Token[] | "unread" | "many";
