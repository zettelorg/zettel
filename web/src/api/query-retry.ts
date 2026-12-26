import { ApiError } from "./errors";

/** How often a failed query is tried again. */
const maxRetries = 1;

/** As many seconds as somebody who waits for a screen can be left waiting. */
const longestWait = 5;

/** The server had no turn for this now, and will in a moment. It was not looked at, so it may be sent again. */
const saysSoon = (error: Error): error is ApiError & { retryAfter: number } =>
  error instanceof ApiError &&
  error.status === 429 &&
  error.retryAfter !== null &&
  error.retryAfter <= longestWait;

/**
 * TanStack Query's `retry` option. A 4xx answer means the request itself was
 * refused, so sending it again gets the same answer and only delays the error.
 * Anything else (a 5xx, a dropped connection, a 429 that says how soon) may be
 * over by the next try.
 */
export function shouldRetryQuery(failureCount: number, error: Error): boolean {
  const refused = error instanceof ApiError && error.status >= 400 && error.status < 500;
  return (!refused || saysSoon(error)) && failureCount < maxRetries;
}

/** Its `retryDelay`: as long as the server says, or a second, as usual. */
export const queryRetryDelay = (_failures: number, error: Error): number =>
  1000 * (saysSoon(error) ? error.retryAfter : 1);
