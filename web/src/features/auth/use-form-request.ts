import { useMutation } from "@tanstack/react-query";
import { useEffect, useState } from "react";

import { ApiError, behaviourOf, errorCode } from "@/api/errors";
import { problemOf, type FormWords, type Problem } from "@/api/form-problem";
import type { ApiErrorCode } from "@/api/types";
import { focusShown } from "@/lib/focus";

interface FormRequestOptions<Input extends string, Body, Answer> extends FormWords<Input> {
  send: (body: Body) => Promise<Answer>;
  /** After the server said yes. The form stays busy until this is through. */
  done: (answer: Answer, body: Body) => unknown;
  /** After the server said no, with its code, for a failure that changes more than the form. */
  failed?: (code: ApiErrorCode | null) => void;
}

/** Seconds until the server takes another attempt, after it said "too many". */
function waitOf(error: unknown): number | null {
  return error instanceof ApiError && error.code === "rate_limited" ? error.retryAfter : null;
}

/**
 * One request that a form sends, and what the form shows meanwhile and afterwards. `send` is
 * ignored while an answer is on its way and while the server asked to wait, so neither a second
 * click nor Enter sends twice. `refuse` shows a problem the form found by itself. A problem with
 * one input moves focus there.
 */
export function useFormRequest<Input extends string, Body, Answer>({
  send,
  done,
  failed,
  ...words
}: FormRequestOptions<Input, Body, Answer>) {
  const [found, setFound] = useState<Problem<Input> | null>(null);
  const { mutate, reset, data, error, variables, isPending, isSuccess } = useMutation({
    mutationFn: send,
    onSuccess: async (answer, body) => {
      await done(answer, body);
    },
    onError: (refusal) => failed?.(errorCode(refusal)),
    // Shown here, where the person is looking. A session that ended is the sign-in dialog's.
    meta: { handles: "form" },
  });

  const wait = waitOf(error);
  useEffect(() => {
    if (wait === null) return;
    // The wait is over: the message goes and the button works again.
    const timer = setTimeout(reset, wait * 1000);
    return () => {
      clearTimeout(timer);
    };
  }, [error, wait, reset]);

  const shownHere = behaviourOf(error) !== "sign_in";
  const problem = found ?? (shownHere ? problemOf(error, words) : null);

  const [form, attach] = useState<HTMLFormElement | null>(null);
  const at = problem?.at;
  useEffect(() => {
    // To the input that has to change, where its message is read out and Tab goes on from.
    const input = at === undefined ? null : form?.elements.namedItem(at);
    if (input instanceof HTMLElement) focusShown(input);
    // Again for every refusal, also when it is about the same input as the last one.
  }, [at, form, found, error]);

  return {
    /** For the `ref` of the form, whose inputs are named as in `inputs`. */
    attach,
    problem,
    /** The code the server refused the last attempt with, until the next attempt. */
    failure: errorCode(error),
    /** What the last attempt sent, for a way on that needs it again. Gone with `forget`. */
    sent: variables,
    /** Drops the last attempt and what is typed into the form, as before the page is left. */
    forget: (): void => {
      reset();
      form?.reset();
    },
    pending: isPending,
    /** The server said yes, and `done` is through. Never true before that. */
    succeeded: isSuccess,
    /** What the server answered with, once it has succeeded. */
    answer: isSuccess ? data : undefined,
    waiting: wait !== null,
    send: (body: Body): void => {
      if (isPending || wait !== null) return;
      setFound(null);
      mutate(body);
    },
    refuse: (problem: Problem<Input>): void => {
      reset();
      setFound(problem);
    },
  };
}
