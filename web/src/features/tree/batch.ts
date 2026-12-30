import { errorCode } from "@/api/errors";
import type { PageId } from "@/api/types";

import type { MoveConsent, MoveInput, MoveQuestion } from "./actions";
import { asError } from "./reading";

/**
 * Changes that were sent together: each has an answer of its own, and the person hears of all of them
 * at once. They are asked one question about however many pages, and told each reason once.
 */

/** What a refusal of a move asks the person, or `null` for one that asks nothing. */
function asksAbout(error: unknown): keyof MoveConsent | null {
  const code = errorCode(error);
  if (code === "access_would_change") return "access_change";
  return code === "would_be_public" ? "public" : null;
}

/** Whether a move was refused only to ask the person: the question is put, and nothing failed. */
export const isMoveQuestion = (error: unknown): boolean => asksAbout(error) !== null;

/** A move that the server refused. */
export interface Refusal {
  move: MoveInput;
  error: unknown;
}

/** What the person is asked about the moves that need their yes, one question for each thing. */
export const questions = (
  refusals: readonly Refusal[],
  agreed: MoveConsent,
  batch: readonly PageId[],
): MoveQuestion[] =>
  (["access_change", "public"] as const).flatMap((about) => {
    const moves = refusals.filter(({ error }) => asksAbout(error) === about);
    return moves.length === 0
      ? []
      : [{ moves: moves.map(({ move }) => move), batch, about, agreed }];
  });

/** Of refusals that are no questions, the first with each reason: more say nothing new. */
export function reasons(errors: readonly unknown[]): unknown[] {
  const known = new Map<string | null, unknown>();
  for (const error of errors) {
    const code = errorCode(error);
    if (!isMoveQuestion(error) && !known.has(code)) known.set(code, error);
  }
  return [...known.values()];
}

/**
 * The answers to changes that were sent together, once all of them are there. It fails if one of
 * them did: a failure says more than a question, which is put to the person anyway.
 */
export async function together<Output>(sent: readonly Promise<Output>[]): Promise<Output[]> {
  const answers: Output[] = [];
  const errors: unknown[] = [];
  for (const one of await Promise.allSettled(sent)) {
    if (one.status === "fulfilled") answers.push(one.value);
    else errors.push(one.reason);
  }
  if (errors.length === 0) return answers;
  throw asError(errors.find((error) => !isMoveQuestion(error)) ?? errors[0]);
}
