import { ApiError, behaviourOf, errorCode, errorMessage } from "@/api/errors";
import type { ApiErrorCode } from "@/api/types";

/**
 * The refusals a screen explains itself, each with what to do next. `handles` goes into the
 * mutation's `meta`, so that no toast repeats what the screen says already.
 */
export interface Refusals {
  readonly handles: readonly ApiErrorCode[];
  /** The screen's own sentence for `error`, or `null` when it has none. */
  explain(error: unknown): string | null;
}

/** `refusals(["last_owner", "Make someone else an owner first."])` */
export function refusals(...entries: readonly (readonly [ApiErrorCode, string])[]): Refusals {
  const sentences = new Map(entries);
  return {
    handles: [...sentences.keys()],
    explain: (error) => {
      const code = errorCode(error);
      return code === null ? null : (sentences.get(code) ?? null);
    },
  };
}

const none = refusals();

/** What a form or a dialog says about a failed request, and the input it is about. */
export interface Failure {
  message: string;
  /** The name of the request's field to change, when the server named one. */
  field: string | null;
}

function waitFor(seconds: number | null): string {
  if (seconds === null) return "Too many attempts. Wait a moment, then try again.";
  const wait = seconds === 1 ? "1 second" : `${seconds} seconds`;
  return `Too many attempts. Wait ${wait}, then try again.`;
}

/**
 * What the screen itself has to show of `error`: a refusal it explains, or one that belongs next
 * to the form. `null` when a toast or the sign-in dialog says it already, and when nothing failed.
 */
export function failureOf(error: unknown, known: Refusals = none): Failure | null {
  if (error == null) return null;
  const field = error instanceof ApiError ? (error.body?.field ?? null) : null;
  const explained = known.explain(error);
  if (explained !== null) return { message: explained, field };
  if (behaviourOf(error) !== "inline") return null;
  if (error instanceof ApiError && error.code === "rate_limited") {
    return { message: waitFor(error.retryAfter), field: null };
  }
  return { message: errorMessage(error), field };
}

/** The message for the input called `field`, when the failure is about it. */
export function errorAt(failure: Failure | null, field: string): string | null {
  return failure?.field === field ? failure.message : null;
}

/** The message for the form as a whole: a failure about none of its `fields`. */
export function errorBeside(failure: Failure | null, fields: readonly string[]): string | null {
  if (failure === null) return null;
  return failure.field !== null && fields.includes(failure.field) ? null : failure.message;
}

const UNEXPLAINED = "That did not work. Try again, or cancel.";

/** For `failureMessage` of an `AlertDialog`: the screen's sentence, or that it did not work. */
export function dialogFailure(known: Refusals = none): (error: unknown) => string {
  return (error) => failureOf(error, known)?.message ?? UNEXPLAINED;
}
