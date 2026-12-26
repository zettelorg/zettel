import { useQueryClient, type QueryKey } from "@tanstack/react-query";
import { useRef } from "react";

import { ApiError, behaviourOf } from "@/api/errors";
import { refusals, settle, useChange, type Refusals } from "@/features/settings";

type ChangeOptions<Input, Answer> = Parameters<typeof useChange<Input, Answer>>[0];

/**
 * Whether the server said no. Only then is it known that nothing was changed. No answer at all, an
 * answer from something in between, or a failure inside the server leave open what was done.
 */
export function wasRefused(error: unknown): boolean {
  return error instanceof ApiError && error.body !== null && error.status < 500;
}

/** What is said in place of "it was not done" when nobody knows. */
export const UNKNOWN = "We don't know if this went through.";

const lookFirst: Refusals = {
  explain: () =>
    "The server did not say. What is shown here was asked for again: look at it before you try again.",
};

const nothingKnown = refusals();

/**
 * For a form, which says a failure at its fields: the sentence for an answer that never came, or
 * `null` when the server did answer and the form's own words apply.
 *
 *     error={unknownOutcome(change.error) ?? messageAt(problem, "form")}
 */
export function unknownOutcome(error: unknown): string | null {
  if (error == null || wasRefused(error) || behaviourOf(error) === "sign_in") return null;
  return `${UNKNOWN} ${lookFirst.explain(error) ?? ""}`;
}

export interface SureChangeOptions<Input, Answer> extends ChangeOptions<Input, Answer> {
  /** The lists that show what the change did. */
  lists: readonly QueryKey[];
}

/**
 * A change to who can open something, or to what is there at all. It adds two things to a change
 * of the settings screens, for every screen where a wrong word about access is expensive:
 *
 * - The lists are asked for again before the change counts as answered, whatever the answer was.
 *   So a row is on its way until the screen shows what the server says, and a list that could not
 *   be asked for again is one its screen marks as out of date (`OutOfDate`).
 * - An answer that never came is not a refusal. It is said as "We don't know if this went
 *   through", never as "it was not done".
 */
export function useSureChange<Input, Answer>({
  lists,
  ...options
}: SureChangeOptions<Input, Answer>) {
  const client = useQueryClient();
  const lost = useRef(new Set<Input>());
  return useChange<Input, Answer>({
    ...options,
    send: async (input) => {
      lost.current.delete(input);
      let answer: Answer;
      try {
        answer = await options.send(input);
      } catch (error) {
        if (!wasRefused(error)) lost.current.add(input);
        throw error;
      }
      // Still on its way: the row is busy until the screen shows what the server says.
      await settle(client, null, ...lists);
      return answer;
    },
    // After a failure the lists are asked for once an early change was taken back, and the
    // failure is said only when they are there.
    settled: async (answer, error, input) => {
      if (error !== null) await settle(client, error, ...lists);
      await options.settled?.(answer, error, input);
    },
    notDone: (input) => (lost.current.has(input) ? UNKNOWN : options.notDone(input)),
    known: (input) =>
      lost.current.has(input) ? lookFirst : (options.known?.(input) ?? nothingKnown),
  });
}
