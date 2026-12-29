import { CancelledError } from "@tanstack/react-query";

import { ApiError, NoAnswer } from "../api/errors";

const caught: unknown[] = [];

/**
 * What the router of a test is told when one of its routes has caught what its screen threw. The route
 * shows "Something went wrong" where the screen was and the rest of the app goes on, so a test that looks
 * at something else would pass over a screen that crashed. It is noted here, and the test fails when it ends
 * unless it has taken the error.
 *
 * A refusal of the played server is an answer that the test chose, and a request that was given up is
 * no crash either: the screens for those are tested by what they show.
 */
export function noteCaught(error: unknown): void {
  if (error instanceof ApiError || error instanceof NoAnswer || error instanceof CancelledError)
    return;
  caught.push(error);
}

/**
 * What routes have caught since this was asked last, each as a text: where it was thrown, for an error. A test
 * whose screen throws on purpose takes it.
 */
export function takeRouteErrors(): string[] {
  return caught
    .splice(0)
    .map((error) => (error instanceof Error ? error.stack : undefined) ?? String(error));
}
