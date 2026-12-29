import type { Mistake } from "./mistake";

/**
 * What the page asks of the worker that draws, and what that answers. The page has the source and
 * the colours; the library that makes a picture of them is in the worker and nowhere else.
 */

/** What a picture is asked of. */
export interface Wanted {
  source: string;
  /** The colours of the page, by the names that diagrams have for them. */
  variables: Record<string, string | boolean>;
}

/** A picture as the library gives it, before the page has made it inert (`inert.ts`). */
export interface Raw {
  svg: string;
  width: number;
  height: number;
  /** The kind of diagram, in the library's word for it. */
  kind: string;
}

/** What the worker makes of a source. That it took too long is said by the page, which ended it. */
export type Answer =
  | { is: "drawn"; raw: Raw }
  | { is: "mistaken"; mistake: Exclude<Mistake, { is: "slow" }> };
