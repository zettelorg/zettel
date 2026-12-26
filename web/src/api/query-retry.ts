import { ApiError } from "./errors";

/** How often a failed query is tried again. */
const maxRetries = 1;

/** As many seconds as somebody who waits for a screen can be left waiting. */
const longestWait = 5;

/**
 * After how many seconds the server has a turn for this, if that is soon. It was not looked at, so it may be sent
 * again.
 */
function soon(error: Error): number | null {
  if (!(error instanceof ApiError) || error.status !== 429 || error.retryAfter === null)
    return null;
  return error.retryAfter <= longestWait ? error.retryAfter : null;
}

/**
 * TanStack Query's `retry` option. A 4xx answer means the request itself was
 * refused, so sending it again gets the same answer and only delays the error.
 * Anything else (a 5xx, a dropped connection, a 429 that says how soon) may be
 * over by the next try.
 */
export function shouldRetryQuery(failureCount: number, error: Error): boolean {
  const refused = error instanceof ApiError && error.status >= 400 && error.status < 500;
  return (!refused || soon(error) !== null) && failureCount < maxRetries;
}

/** Its `retryDelay`: as long as the server says, or a second, as usual. */
export const queryRetryDelay = (_failures: number, error: Error): number =>
  1000 * (soon(error) ?? 1);
