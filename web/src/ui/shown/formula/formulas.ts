import { Turns } from "../worker/turns";

import type { Answer, Piece, Wanted } from "./protocol";
import { spawn } from "./spawn";

/** How long the worker may answer nothing. A formula of a page takes a few thousandths of a second. */
export const PATIENCE_MS = 3_000;

/** The longest source that is read. */
export const MAX_SOURCE = 5_000;

/** How many formulas are remembered as they are drawn: a page that is drawn again has them at once. */
const REMEMBERED = 500;

const keyOf = ({ source, isDisplay }: Wanted): string => `${isDisplay ? "1" : "0"}${source}`;

/** Every formula of this tab is read by one worker, in turn (`worker/turns.ts`). */
const reader = new Turns<Wanted, Answer>({ spawn, keyOf, patience: PATIENCE_MS });

/** What comes of a source: what it is drawn as, or why it is not. */
export type Read =
  | { is: "read"; pieces: readonly Piece[] }
  /** Somebody has to change the source. */
  | { is: "mistaken"; words: string }
  /** What reads formulas could not be fetched. */
  | { is: "lost" };

export const TOO_LONG = "This formula is too long to be drawn.";
export const TOO_SLOW = "This formula takes too long to draw.";

export const FORMULA_LOST = "What draws formulas could not be loaded.";

/** Why there is only the source. */
export const wordsOf = (read: Exclude<Read, { is: "read" }>): string =>
  read.is === "lost" ? FORMULA_LOST : read.words;

const known = new Map<string, Read>();

/** Forgets the oldest first: a map keeps the order in which it was filled. */
function remember(key: string, read: Read): void {
  known.delete(key);
  known.set(key, read);
  for (const oldest of known.keys()) {
    if (known.size <= REMEMBERED) return;
    known.delete(oldest);
  }
}

/** What is known of a formula without asking, or `null`. */
export const knownOf = (wanted: Wanted): Read | null =>
  wanted.source.length > MAX_SOURCE
    ? { is: "mistaken", words: TOO_LONG }
    : (known.get(keyOf(wanted)) ?? null);

export interface Asked {
  read: Promise<Read>;
  /** Takes the question back, if the formula still waits its turn. */
  drop: () => void;
}

/** Asks what a formula is drawn as. The page's thread gives the source away, and gets elements as data. */
export function ask(wanted: Wanted): Asked {
  const now = knownOf(wanted);
  if (now !== null) return { read: Promise.resolve(now), drop: () => undefined };
  const { answer, drop } = reader.ask(wanted);
  const read = answer.then((told): Read => {
    // Nothing is remembered of what was not fetched: it may come the next time.
    if (told.is === "lost") return told;
    const came: Read = told.is === "slow" ? { is: "mistaken", words: TOO_SLOW } : told.done;
    remember(keyOf(wanted), came);
    return came;
  });
  return { read, drop };
}
