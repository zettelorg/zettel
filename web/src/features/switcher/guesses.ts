import type { TextQuestion, TextState } from "@/features/search";

import { answerTo } from "./answer";
import { REST_MS } from "./last-rows";
import type { Clock } from "./view";

/**
 * Titles that only resemble what was typed: a word is missing in them, or was taken for another.
 * This browser finds them at once, and knows titles only. The server knows the text of pages too,
 * and orders both together, so whatever it finds is the better list. A guess waits for it, and so do
 * the actions and the offer of a new page, which stand below everything that was found: shown
 * before, they would be pushed down under the pointer.
 */

/** How long after the last key all of that is shown, when the server has not answered by then. */
export const GUESS_AFTER_MS = REST_MS;

/** What the server has said of what is typed. */
export type Verdict =
  /** It is asked, and has not answered. */
  | "waiting"
  /** It has found pages. */
  | "found"
  /** It has none, could not be asked, or is not asked at all: the guesses are the best there is. */
  | "none";

export function verdictOf(question: TextQuestion | null, state: TextState | undefined): Verdict {
  if (question === null || state === undefined) return "none";
  if (state.status === "idle" || state.status === "failed") return "none";
  const answer = answerTo(question, state);
  if (answer === null) return "waiting";
  return answer.hits.length > 0 ? "found" : "none";
}

/**
 * Whether the place below what this browser finds is free: no rows of an earlier answer hold it
 * until the server answers. Rows that came in above them would move them.
 */
export const placeIsFree = (state: TextState | undefined): boolean =>
  state?.answer == null || state.answer.hits.length === 0;

/**
 * What becomes of the guesses now:
 * - `held`: they are not shown yet, and neither are the actions;
 * - `dropped`: the server has found pages, and they are among those if they are any good;
 * - `shown`: they are, and Enter does not open one by itself, since the server may have better.
 *   What it finds then comes below everything;
 * - `best`: they are, and the first of them is what Enter opens when nothing else is.
 */
export type Guessing = "held" | "dropped" | "shown" | "best";

/**
 * Decides, for one question at a time. Guesses that are shown stay until the next key: taken
 * away again, they would flicker, and one of them may be selected. So a server that answers late
 * with pages that have everything finds the guesses still there, and its pages go below.
 */
export class Guesses {
  readonly #clock: Clock;
  readonly #onDue: () => void;
  #shown = false;
  /** The moment has passed since the last key. */
  #due = false;
  #stop: (() => void) | null = null;

  constructor(clock: Clock, onDue: () => void) {
    this.#clock = clock;
    this.#onDue = onDue;
  }

  /** Another question: its guesses wait anew. */
  asked(): void {
    this.forget();
    this.#stop = this.#clock.after(GUESS_AFTER_MS, () => {
      this.#due = true;
      this.#onDue();
    });
  }

  /** Nothing is asked any more. */
  forget(): void {
    this.#stop?.();
    this.#stop = null;
    this.#shown = false;
    this.#due = false;
  }

  now(verdict: Verdict, free: boolean): Guessing {
    if (verdict === "none") {
      this.#shown = true;
      return "best";
    }
    // After a moment the person sees them, where that moves nothing.
    if (verdict === "waiting" && this.#due && free) this.#shown = true;
    if (this.#shown) return "shown";
    return verdict === "found" ? "dropped" : "held";
  }
}
