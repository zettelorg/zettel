import type { Wish } from "./talk";

/** What can be done with marked text, in the order in which it is offered. */
export const CHANGES = [
  { task: "improve", label: "Improve writing" },
  { task: "correct", label: "Fix spelling and grammar" },
  { task: "shorten", label: "Make shorter" },
  { task: "lengthen", label: "Make longer" },
  { task: "simplify", label: "Simplify" },
  { task: "summarise", label: "Summarise" },
] as const satisfies readonly { task: Wish["task"]; label: string }[];

/** What stands above a suggestion: what was asked for. */
export function wishWords(wish: Wish): string {
  switch (wish.task) {
    case "translate":
      return `Translate into ${wish.language}`;
    case "own":
      return wish.instruction;
    case "continue":
      return "Continue writing";
    case "improve":
    case "correct":
    case "shorten":
    case "lengthen":
    case "simplify":
    case "summarise":
      return CHANGES.find(({ task }) => task === wish.task)?.label ?? "";
  }
}

export const CHANGED = "This text was changed since you asked.";
export const GONE = "This text is no longer on the page. You can still copy the suggestion.";
export const NOTHING = "The language model said nothing.";
