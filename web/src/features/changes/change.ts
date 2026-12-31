import { useMutation, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";

import { behaviourOf, errorCode } from "@/api/errors";
import { LOOK_FIRST, NOT_ASKED, UNKNOWN, unknownOutcome } from "@/api/outcome";
import type { ApiErrorCode } from "@/api/types";
import { showToast } from "@/ui";

import { said, shownHere, type Refusals } from "./refusals";

/** A change that was refused, with the whole sentence about it. */
export interface Failure {
  /** The row of the list it was about. */
  row: string;
  message: string;
}

export interface ChangeOptions<Input, Answer> {
  send: (input: Input) => Promise<Answer>;
  /**
   * What did not happen, with the name of what it was about: "Cy's role was not changed." The
   * reason follows it.
   */
  notDone: (input: Input) => string;
  /**
   * What is said when nobody knows whether it happened, with the name of what it was about: "We
   * don't know if Cy's role was changed." Without it the sentence names nothing, which is enough
   * where one thing can be changed at a time.
   */
  unknown?: (input: Input) => string;
  /**
   * What to do when nobody knows, where nothing on the screen shows whether it happened: "Try to
   * sign in with the new one." Without it the sentence says to look at what is shown.
   */
  look?: string;
  /** The screen's own words for the refusals of this change. */
  known?: (input: Input) => Refusals;
  /**
   * Which row of a list the change is about, for a list where several changes can be on their
   * way at once. The list then shows row by row what is pending and what failed.
   */
  row?: (input: Input) => string;
  /** Refusals that mean it is done already, such as "no such device" for a sign-out. */
  wanted?: readonly ApiErrorCode[];
  /** Shows the change before the server has taken it, and returns how to take it back. */
  early?: (input: Input) => Promise<() => void>;
  done?: (answer: Answer, input: Input) => unknown;
  /** After the answer, whatever it was: the place to ask for the lists again. */
  settled?: (answer: Answer | undefined, error: Error | null, input: Input) => unknown;
  /** There is a secret in what is sent, so nothing of it is kept once its form is gone. */
  secret?: true;
  /** Changes with the same scope are sent one after another, in the order they were made. */
  scope?: string;
}

type Outcome<Input> =
  | { status: "pending" }
  | { status: "failed"; input: Input; error: Error; at: number };

/** How long a failure has to be on the screen before it counts as read. */
export const READ_AFTER_MS = 4000;

/**
 * Whether a question to the server has failed since `since`, or waits for a connection: what the
 * screen shows was then not brought up to date, whatever was asked for again.
 */
export function couldNotAsk(client: QueryClient, since: number): boolean {
  return client
    .getQueryCache()
    .findAll()
    .some(
      ({ state }) =>
        state.fetchStatus === "paused" ||
        (state.status === "error" && state.errorUpdatedAt >= since),
    );
}

/** How the failure of one change is said. */
export interface OutcomeWords {
  notDone: string;
  unknown?: string | undefined;
  look?: string | undefined;
  known?: Refusals | undefined;
}

/**
 * The whole sentence about a failure. `stale`: the screen could not ask the server what is there now, so
 * what it shows is as old as it was.
 */
export function outcomeWords(error: unknown, words: OutcomeWords, stale: boolean): string {
  const why = said(error, words.known);
  // It was done, and only what it answered is lost.
  if (errorCode(error) === "already_done") return why;
  // No answer came, or the server broke over it: nobody knows whether it was done, so nobody
  // says that it was not. Whoever settles the change has asked for what is there by now.
  if (unknownOutcome(error) === null) return `${words.notDone} ${why}`;
  return `${words.unknown ?? UNKNOWN} ${words.look ?? (stale ? NOT_ASKED : LOOK_FIRST)}`;
}

/**
 * A change on a settings screen, and where its failure is said: in the place it was made, as
 * long as that place is there. A form shows `error` at its fields, a list shows `failures` above
 * its rows. When the place has gone before the answer, or goes before anyone could have read it,
 * the failure becomes a toast, so that nothing fails unseen. The sentence names what the change
 * was about from what was sent, so it holds when that row has left the list.
 *
 * A failure is said once. One that a confirm dialog asked for (`confirmed`) is the dialog's to
 * say, with `explain`, also after the dialog was left. And it is said only when the request has
 * settled, which is after the lists and the session were asked again: by then the screen knows
 * whether the refusal was about what was changed, or about the viewer.
 */
export function useChange<Input, Answer>(options: ChangeOptions<Input, Answer>) {
  const [outcomes, setOutcomes] = useState<ReadonlyMap<string, Outcome<Input>>>(new Map());
  // The same, at once: a screen that goes in the same moment is never drawn with the new state,
  // and its last look has to find the failure all the same.
  const held = useRef(outcomes);
  const note = (row: string | undefined, outcome: Outcome<Input> | null) => {
    if (row === undefined) return;
    const next = new Map(held.current);
    if (outcome === null) next.delete(row);
    else next.set(row, outcome);
    held.current = next;
    setOutcomes(next);
  };

  const client = useQueryClient();
  // The failures after which the screen could not ask the server what is there now.
  const [unasked, setUnasked] = useState<ReadonlySet<unknown>>(() => new Set());
  const { notDone, known } = options;
  const sentence = (input: Input, error: unknown, stale = unasked.has(error)): string => {
    const { unknown, look } = options;
    const words = {
      notDone: notDone(input),
      unknown: unknown?.(input),
      look,
      known: known?.(input),
    };
    return outcomeWords(error, words, stale);
  };
  const tell = (input: Input, error: Error, stale?: boolean) => {
    showToast({ title: sentence(input, error, stale), tone: "danger", timeout: 0 });
  };

  // The attempts a confirm dialog is waiting for.
  const byDialog = useRef(new Set<Input>());
  // What the screen holds when it goes, for the last look at it.
  const here = useRef(true);
  const latest = useRef(tell);
  useEffect(() => {
    latest.current = tell;
  });
  useEffect(() => {
    here.current = true;
    return () => {
      here.current = false;
      const unread = Date.now() - READ_AFTER_MS;
      for (const outcome of held.current.values()) {
        if (outcome.status === "failed" && outcome.at > unread) {
          latest.current(outcome.input, outcome.error);
        }
      }
    };
  }, []);

  const fail = (input: Input, error: Error, stale: boolean) => {
    const row = options.row?.(input);
    const code = errorCode(error);
    const quiet =
      behaviourOf(error) === "sign_in" || (code !== null && options.wanted?.includes(code));
    // A confirm dialog says its own failures, also when it was left before the answer.
    if (quiet === true || byDialog.current.has(input)) note(row, null);
    else if (!here.current) tell(input, error, stale);
    else note(row, { status: "failed", input, error, at: Date.now() });
  };

  const mutation = useMutation({
    mutationFn: options.send,
    ...(options.scope !== undefined && { scope: { id: options.scope } }),
    ...(options.secret === true && { gcTime: 0 }),
    onMutate: (input) => {
      note(options.row?.(input), { status: "pending" });
      return options.early?.(input);
    },
    onSuccess: (answer, input) => {
      note(options.row?.(input), null);
      return options.done?.(answer, input);
    },
    onError: (_error, _input, takeBack) => takeBack?.(),
    onSettled: async (answer, error, input) => {
      const since = Date.now();
      try {
        await options.settled?.(answer, error, input);
      } finally {
        if (error !== null) {
          // Only where something was asked for again can that have failed.
          const stale = options.settled !== undefined && couldNotAsk(client, since);
          if (stale) setUnasked((was) => new Set(was).add(error));
          fail(input, error, stale);
        }
        byDialog.current.delete(input);
      }
    },
    meta: shownHere,
  });

  const failures: Failure[] = [...outcomes].flatMap(([row, outcome]) =>
    outcome.status === "failed" ? [{ row, message: sentence(outcome.input, outcome.error) }] : [],
  );

  return {
    ...mutation,
    /**
     * Makes the change for a confirm dialog, which waits for the result and says a failure itself.
     * The list does not say it as well.
     */
    confirmed: (input: Input): Promise<Answer> => {
      byDialog.current.add(input);
      return mutation.mutateAsync(input);
    },
    /** The whole sentence about a failure of this change, as the screen knows things now. */
    explain: (input: Input, error: unknown): string => sentence(input, error),
    /** Whether a change to this row is on its way. */
    pending: (row: string): boolean => outcomes.get(row)?.status === "pending",
    /** The changes that failed, row by row, in the words of the screen as it is now. */
    failures,
    /**
     * The sentence when the answer to the last attempt never came, for the form that made it to
     * show in place of a refusal. `undefined` otherwise.
     */
    lost:
      mutation.status === "error" && unknownOutcome(mutation.error) !== null
        ? sentence(mutation.variables, mutation.error)
        : undefined,
    /**
     * The person goes on: what failed before and was on the screen long enough to be read is said
     * no longer. A failure that has just appeared stays, and so does what is still on its way.
     */
    forget: () => {
      const read = Date.now() - READ_AFTER_MS;
      const old = [...held.current].filter(
        ([, outcome]) => outcome.status === "failed" && outcome.at <= read,
      );
      for (const [row] of old) note(row, null);
    },
  };
}
