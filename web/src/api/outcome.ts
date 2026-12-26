import { ApiError, behaviourOf } from "./errors";

/**
 * Whether the server said no. Only then is it known that nothing was changed. No answer at all, an
 * answer from something in between, or a failure inside the server leave open what was done.
 */
export function wasRefused(error: unknown): boolean {
  return error instanceof ApiError && error.body !== null && error.status < 500;
}

/** What is said in place of "it was not done" when nobody knows. */
export const UNKNOWN = "We don't know if this went through.";

/** What to do about it: the screen has asked the server again by the time this is read. */
export const LOOK_FIRST =
  "The server did not say. What is shown here was asked for again: look at it before you try again.";

/**
 * The sentence for a change whose answer never came, or `null` when the server did answer and
 * the screen's own words for a refusal apply. A session that ended is the sign-in dialog's.
 *
 *     failureMessage={(error) => unknownOutcome(error) ?? `${notDone} ${errorMessage(error)}`}
 */
export function unknownOutcome(error: unknown): string | null {
  if (error == null || wasRefused(error) || behaviourOf(error) === "sign_in") return null;
  return `${UNKNOWN} ${LOOK_FIRST}`;
}
