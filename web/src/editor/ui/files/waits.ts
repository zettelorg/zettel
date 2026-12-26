/**
 * How long something that failed in a way that may pass, a broken connection or a server that is
 * asked too often, waits before each new try by itself. After the last of them it is the person's.
 */
export const WAITS = [1_000, 3_000, 10_000];

/** Longer than this nobody is left to wait without being told: the failure is shown instead. */
export const LONGEST_WAIT = 60_000;
