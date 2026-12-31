import type { Block, HelpLanguage, HelpWish, TextTask } from "@/api/types";

/**
 * What the text of a page and the help with it tell each other. The text knows what is marked and
 * how to put something in its place; whoever helps knows nothing of the editor, and gets blocks and
 * gives blocks. The editor draws both in a part of the page that knows nothing of the app around it,
 * so everything here is a value or a function.
 */

/** What somebody wants to have done, with what belongs to it. */
export type Wish =
  | { task: Exclude<TextTask, "translate" | "own"> }
  | { task: "translate"; language: HelpLanguage }
  | { task: "own"; instruction: HelpWish };

/** What it is to be done with: marked text, or what stands before the place for something new. */
export type HelpText = { blocks: Block[] } | { before: Block[] };

/** A suggestion as far as it has come. Nothing of it is on the page. */
export type Suggestion =
  | { is: "writing"; blocks: readonly Block[] }
  | { is: "whole"; blocks: readonly Block[] }
  /** It ended without all of it, and why. `blocks` has what there is. */
  | { is: "ended"; blocks: readonly Block[]; why: string };

/** Whether this person can have help here. */
export type HelpStanding =
  /** Nobody knows yet, or there is none: then nothing of it is shown. */
  | { is: "off" }
  /** They have not agreed that their text goes where it would go. */
  | { is: "asks"; host: string; model: string; whose: string }
  | { is: "ready" };

export interface Running {
  /** Nothing more is written. What has come until then is told once more. */
  stop: () => void;
  /** Nobody wants it any more, and nobody is told anything of it. */
  leave: () => void;
}

/** Whoever helps with the text. Keep it the same object for as long as the page is shown. */
export interface TextHelp {
  /** The same object until something of it changes. */
  standing: () => HelpStanding;
  subscribe: (listener: () => void) => () => void;
  /** Finds out how it stands, unless somebody has asked before. */
  want: () => void;
  /** They agree. Gives back why that was not stored, or `null`. */
  agree: () => Promise<string | null>;
  /** Asks for it, and tells `hear` whatever comes. Only a press of the person leads here. */
  ask: (wish: Wish, text: HelpText, hear: (now: Suggestion) => void) => Running;
}
