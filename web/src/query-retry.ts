import { ApiError } from "./api/client";

/** How often a failed query is tried again. */
const maxRetries = 1;

/**
 * TanStack Query's `retry` option. A 4xx answer means the request itself was
 * refused, so sending it again gets the same answer and only delays the error.
 * Anything else (a 5xx, a dropped connection) may be over by the next try.
 */
export function shouldRetryQuery(failureCount: number, error: Error): boolean {
  const refused = error instanceof ApiError && error.status >= 400 && error.status < 500;
  return !refused && failureCount < maxRetries;
}
