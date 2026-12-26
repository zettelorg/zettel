/**
 * Characters that are no part of a name: controls, and those that turn the direction of the text
 * around, with which "photo\u202egnp.exe" reads as "photoexe.png".
 */
const UNSEEN = /[\p{Cc}\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]/gu;

/** A name that somebody else chose, as it is shown and said: without what nobody sees. */
export const plainName = (name: string): string => name.replace(UNSEEN, "");
