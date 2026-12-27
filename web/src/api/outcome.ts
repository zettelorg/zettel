import { ApiError, behaviourOf, errorCode } from "./errors";

/**
 * Whether the server said no. Only then is it known that nothing was changed. No answer at all, an
 * answer from something in between, or a failure inside the server leave open what was done.
 */
export function wasRefused(error: unknown): boolean {
  if (!(error instanceof ApiError) || error.body === null) return false;
  return error.status < 500 && error.code !== "already_done";
}

/** What is said in place of "it was not done" when nobody knows. */
export const UNKNOWN = "We don't know if this went through.";

/** What to do about it: the screen has asked the server again by the time this is read. */
export const LOOK_FIRST =
  "The server did not say. What is shown here was asked for again: check it before you do anything else.";

/**
 * The same when the screen could not ask either: the server was still away. What is shown is as
 * old as it was, and nothing says so but this.
 */
export const NOT_ASKED =
  "The server did not say, and what is shown here could not be asked for again. Reload the page and check it before you do anything else.";

/**
 * An answer that never came, in the shape of one that did, so that whatever says a failure by its
 * code finds one here and does not fall back to "try again": trying again is the one thing not
 * to do before looking. It keeps what really happened as its `cause`.
 */
export class AnswerLost extends ApiError {
  constructor(cause: unknown) {
    super(503, "the answer never came", {
      code: "unavailable",
      message: LOOK_FIRST,
      field: null,
      made: null,
    });
    this.name = "AnswerLost";
    this.cause = cause;
  }
}

/** `error` as it is when the server answered with a code, and as an `AnswerLost` otherwise. */
export function withCode(error: unknown): unknown {
  return error instanceof ApiError && error.body !== null ? error : new AnswerLost(error);
}

/**
 * The sentence for a change whose answer never came, or `null` when the server did answer and
 * the screen's own words for a refusal apply. A session that ended is the sign-in dialog's.
 *
 *     failureMessage={(error) => unknownOutcome(error) ?? `${notDone} ${errorMessage(error)}`}
 */
export function unknownOutcome(error: unknown): string | null {
  if (error == null || wasRefused(error) || behaviourOf(error) === "sign_in") return null;
  if (errorCode(error) === "already_done") return null;
  return `${UNKNOWN} ${LOOK_FIRST}`;
}
