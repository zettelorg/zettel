import type { Mistake } from "./mistake";

/**
 * What the page and the worker that draws say to each other. The page has the source and the
 * colours; the library that makes a picture of them is in the worker and nowhere else.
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

export type ToDrawer =
  | ({ is: "draw" } & Wanted)
  /** Asks whether the worker is there. One that is busy with a source does not answer. */
  | { is: "ping" };

export type FromDrawer =
  /** It has the source now. Until then its own file may still be on its way. */
  | { is: "begun" }
  | { is: "here" }
  | { is: "drawn"; raw: Raw }
  | { is: "mistaken"; mistake: Exclude<Mistake, { is: "slow" }> };

/** A worker as the page has it. A test has one of its own making. */
export interface DrawerPort {
  post: (message: ToDrawer) => void;
  /** `failed`: its file did not load, or an error that nothing caught. */
  listen: (on: (said: FromDrawer) => void, failed: () => void) => void;
  /** Ends it, whatever it is doing. */
  close: () => void;
}
