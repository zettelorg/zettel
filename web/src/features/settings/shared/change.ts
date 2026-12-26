import { useMutation } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";

import { behaviourOf, errorCode } from "@/api/errors";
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
   * reason follows it. Or `"said_by_dialog"` for a change that only a confirm dialog makes, which
   * says both itself, also after it was left.
   */
  notDone: ((input: Input) => string) | "said_by_dialog";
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
  /** Changes with the same scope are sent one after another, in the order they were made. */
  scope?: string;
}

type Outcome<Input> =
  | { status: "pending" }
  | { status: "failed"; input: Input; error: Error; at: number };

/** How long a failure has to be on the screen before it counts as read. */
const READ_AFTER_MS = 4000;

/**
 * A change on a settings screen, and where its failure is said: in the place it was made, as
 * long as that place is there. A form shows `error` at its fields, a list shows `failures` above
 * its rows. When the place has gone before the answer, or goes before anyone could have read it,
 * the failure becomes a toast, so that nothing fails unseen. The sentence names what the change
 * was about from what was sent, so it holds when that row has left the list.
 */
export function useChange<Input, Answer>(options: ChangeOptions<Input, Answer>) {
  const [outcomes, setOutcomes] = useState<ReadonlyMap<string, Outcome<Input>>>(new Map());
  const note = (row: string | undefined, outcome: Outcome<Input> | null) => {
    if (row === undefined) return;
    setOutcomes((now) => {
      const next = new Map(now);
      if (outcome === null) next.delete(row);
      else next.set(row, outcome);
      return next;
    });
  };

  const { notDone, known } = options;
  const sentence = (input: Input, error: Error): string =>
    notDone === "said_by_dialog"
      ? said(error, known?.(input))
      : `${notDone(input)} ${said(error, known?.(input))}`;
  const tell = (input: Input, error: Error) => {
    showToast({ title: sentence(input, error), tone: "danger", timeout: 0 });
  };

  // What the screen holds when it goes, for the last look at it.
  const here = useRef(true);
  const latest = useRef({ outcomes, tell });
  useEffect(() => {
    latest.current = { outcomes, tell };
  });
  useEffect(() => {
    here.current = true;
    return () => {
      here.current = false;
      const unread = Date.now() - READ_AFTER_MS;
      for (const outcome of latest.current.outcomes.values()) {
        if (outcome.status === "failed" && outcome.at > unread) {
          latest.current.tell(outcome.input, outcome.error);
        }
      }
    };
  }, []);

  const fail = (input: Input, error: Error) => {
    const row = options.row?.(input);
    const code = errorCode(error);
    const quiet =
      behaviourOf(error) === "sign_in" || (code !== null && options.wanted?.includes(code));
    // A confirm dialog says its own failures, also when it was left before the answer.
    if (quiet === true || notDone === "said_by_dialog") note(row, null);
    else if (!here.current) tell(input, error);
    else note(row, { status: "failed", input, error, at: Date.now() });
  };

  const mutation = useMutation({
    mutationFn: options.send,
    ...(options.scope !== undefined && { scope: { id: options.scope } }),
    onMutate: (input) => {
      note(options.row?.(input), { status: "pending" });
      return options.early?.(input);
    },
    onSuccess: (answer, input) => {
      note(options.row?.(input), null);
      return options.done?.(answer, input);
    },
    onError: (error, input, takeBack) => {
      takeBack?.();
      fail(input, error);
    },
    onSettled: (answer, error, input) => options.settled?.(answer, error, input),
    meta: shownHere,
  });

  const failures: Failure[] = [...outcomes].flatMap(([row, outcome]) =>
    outcome.status === "failed" ? [{ row, message: sentence(outcome.input, outcome.error) }] : [],
  );

  return {
    ...mutation,
    /** Whether a change to this row is on its way. */
    pending: (row: string): boolean => outcomes.get(row)?.status === "pending",
    /** The changes that failed, row by row, in the words of the screen as it is now. */
    failures,
  };
}
