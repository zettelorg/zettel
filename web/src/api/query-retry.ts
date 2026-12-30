import { ApiError, errorCode } from "./errors";

/** How often a failed query is tried again. */
const maxRetries = 1;

/** As many seconds as somebody who waits for a screen can be left waiting. */
const longestWait = 5;

/** What becomes of a query that failed: it is asked again after so many seconds, or never. */
type Again = { again: true; after: number } | { again: false };

const never: Again = { again: false };

/**
 * After how many seconds a query may be asked again.
 *
 * - The server has no turn for it now (429), and did not look at it: when it says that it will soon.
 * - The server cannot answer at the moment, as while its database is away (`unavailable`): when it
 *   says, and never later than somebody can be left waiting, since it may be back at any moment.
 * - Any other 4xx means that the request itself was refused. Sent again it gets the same answer,
 *   and that only delays the error.
 * - Anything else (another 5xx, a dropped connection) may be over a second later.
 */
function again(error: Error): Again {
  if (!(error instanceof ApiError)) return { again: true, after: 1 };
  const { status, retryAfter } = error;
  if (status === 429) {
    return retryAfter !== null && retryAfter <= longestWait
      ? { again: true, after: retryAfter }
      : never;
  }
  if (status >= 400 && status < 500) return never;
  if (errorCode(error) === "unavailable" && retryAfter !== null)
    return { again: true, after: Math.min(retryAfter, longestWait) };
  return { again: true, after: 1 };
}

/** TanStack Query's `retry` option: once, if the failure can be over by then. */
export const shouldRetryQuery = (failureCount: number, error: Error): boolean =>
  failureCount < maxRetries && again(error).again;

/** Its `retryDelay`: as long as the server says, or a second, as usual. */
export function queryRetryDelay(_failures: number, error: Error): number {
  const next = again(error);
  return 1000 * (next.again ? next.after : 1);
}
