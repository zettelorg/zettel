/** Why there is no picture of a source. */
export type Mistake =
  /** Somebody has to change the source. */
  | { is: "source"; words: string }
  /** What draws it could not be fetched. */
  | { is: "lost" }
  /** It kept what draws it busy for too long, and that was ended (`drawer.ts`, `worker/turns.ts`). */
  | { is: "slow" };

/** Said of a diagram that was ended, wherever one is shown. */
export const TOO_SLOW = "This diagram takes too long to draw.";
