import type { MeaningFound, MeaningProblem, MeaningUnfit } from "@/api/types";

import { troubles } from "./words";

/** As many questions in other languages with a wrong page say that a model does not know those languages. */
const MANY_WRONG = 3;

/** What went wrong with a model that answered before, and what to do about it. */
export function problemWords(problem: MeaningProblem): string {
  switch (problem.why) {
    case "provider":
      return troubles[problem.failure.why];
    case "key_unreadable":
      return "The server cannot read the key of the connection: it was stored with another ZETTEL_SECRET_KEY. Enter it again under Assistant.";
    case "no_address":
      return "What is stored as the address of the connection is none. Enter it again under Assistant.";
    case "other_numbers":
      return `It gives ${problem.numbers} numbers for a text now, and gave another count when it was tried. Another model may be behind the name. Try it again below.`;
    case "other_model":
      return "Another model answers under the same name, and what it says cannot be compared with what was stored. Get the old one back, or try the new one below.";
  }
}

/** In the words of the provider, if it said anything. */
export function saidBy(problem: MeaningProblem): string | null {
  return problem.why === "provider" ? problem.failure.said : null;
}

/** Why a model cannot be used for this. */
export function unfitWords(reason: MeaningUnfit): string {
  switch (reason.why) {
    case "problem":
      return problemWords(reason.problem);
    case "numbers":
      return `It gives ${reason.numbers} numbers for a text. Either that is not as many as you asked for, or it is fewer than 32 or more than 4,096. Leave the count empty, or choose another model.`;
    case "reads_too_little":
      return "It leaves out the end of a text of a few lines, and does not say so. Much of a page would never be found. Choose another model, or have the program read longer texts.";
    case "tells_nothing_apart":
      return "To it, a page that answers a question is no nearer than one that has nothing to do with it. Either it is a model for another purpose, or it wants words in front of every text that it did not get: look at what its maker says, and enter them under More.";
    case "too_few_right":
      return `It found the right page for only ${reason.right} of ${reason.of} questions. It may want words in front of every text that it did not get: look at what its maker says, and enter them under More.`;
  }
}

/** What a model has found, as sentences that somebody can decide by. */
export function foundWords(found: MeaningFound, ofThisServer: MeaningFound): string[] {
  const { wrong_in_others: wrong, unanswered_in_others: all } = found;
  return [
    `For ${found.right} of ${found.answered} questions it found the page that answers them. The model of this server finds ${ofThisServer.right}.`,
    found.wrong === 0
      ? `For ${found.unanswered} questions that no page answers, it rightly showed nothing.`
      : `For ${found.wrong} of ${found.unanswered} questions that no page answers, it showed one all the same. The model of this server does so for ${ofThisServer.wrong}.`,
    wrong === 0
      ? `In other languages than English it showed no wrong pages (of ${all} questions).`
      : `In other languages than English it showed wrong pages for ${wrong} of ${all} questions.`,
  ];
}

/**
 * How many numbers somebody wants for a text, as they write it: "1,024" and "1.024" as well. `undefined` for nothing, and `null`
 * for what no model gives.
 */
export function readNumbers(typed: string): number | null | undefined {
  const digits = typed.replaceAll(/[\s,.'’]/g, "");
  if (digits === "") return typed.trim() === "" ? undefined : null;
  const count = /^\d{1,4}$/.test(digits) ? Number(digits) : 0;
  return count >= 32 && count <= 4096 ? count : null;
}

/** Whether questions in other languages than English show what has nothing to do with them. */
export function failsInOthers({ wrong_in_others: wrong }: MeaningFound): boolean {
  return wrong >= MANY_WRONG;
}

/** About how long something takes: "about 3 hours". */
export function durationWords(minutes: number): string {
  if (minutes <= 1) return "about a minute";
  if (minutes < 90) return `about ${minutes} minutes`;
  const hours = Math.round(minutes / 60);
  return hours < 48 ? `about ${hours} hours` : `about ${Math.round(hours / 24)} days`;
}
