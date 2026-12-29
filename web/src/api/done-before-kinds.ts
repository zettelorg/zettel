import type { ApiError, Lost } from "./errors";
import type { Ask } from "./found-again";
import type { RequestInput, RouteKey } from "./request";
import type { ApiRoutes, Made } from "./types";

/**
 * What the tables of `done-before.ts` are made of: each says, for the changes of one area, where
 * the answer of a change is once more.
 */

export type Change = Exclude<RouteKey, `GET ${string}`>;

interface Done<Route extends RouteKey> {
  ask: Ask;
  input: RequestInput<Route>;
  /** What the change made, if the server says so. */
  made: Made | null;
}

/**
 * The answer of a route once more, or what was in it when it cannot be had again. `undefined` is
 * for a thing that is gone. What is read again is how things are now, which can be newer than the
 * change: a screen that takes an answer for what it has just sent needs an entry that compares.
 */
export type Again<Route extends RouteKey> = (
  done: Done<Route>,
) => Promise<ApiRoutes[Route]["response"] | ApiError | Lost | undefined>;

/** The answer was empty. */
export const nothing = () => Promise.resolve(null);
/** The answer had the secret of something new in it. */
export const secret = () => Promise.resolve("secret" as const);
/** The answer was a new link in the place of an older one. */
export const link = () => Promise.resolve("link" as const);
/** The screen that asked says itself what to do now. */
export const asked = () => Promise.resolve("news" as const);
/** The server never says it here: it takes no notice of the name, or nothing is changed. */
export const never = () => Promise.resolve(undefined);
