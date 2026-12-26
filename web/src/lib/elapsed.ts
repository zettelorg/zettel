/**
 * A moment for measuring how long something took: milliseconds that only ever go forward. The clock
 * of the day is set by people and by the network, and can jump back by an hour; whatever compares
 * two moments, or says when something is due, counts from this one.
 */
export const elapsed = (): number => performance.now();
