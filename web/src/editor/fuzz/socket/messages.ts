/** What the page socket carries, without its encoding. */

import type { ClockRange } from "../../collab/rescue";

/** An entry of a page's log, and the server start that wrote it. */
export interface Point {
  seq: number;
  epoch: number;
}

export interface Join {
  type: "join";
  clientId: number;
  /** The last entry this browser knows of. */
  point: Point | null;
  stateVector: Uint8Array;
}

export type ToServer =
  | Join
  /** The next update puts back these characters, which this client typed before and somebody deleted. */
  | { type: "putBack"; clocks: readonly ClockRange[] }
  | { type: "update"; update: Uint8Array };

export type ToBrowser =
  | {
      type: "log";
      point: Point;
      /** How many updates of this socket are stored. */
      received: number;
      updates: Uint8Array[];
    }
  | {
      type: "document";
      point: Point;
      /**
       * What became of the browser's point: `known` when it had none or the server can vouch for it,
       * `restored` when the server was put back to an older state, `cleaned` when it cannot tell.
       */
      history: "known" | "restored" | "cleaned";
      /** Of the server. */
      stateVector: Uint8Array;
      /** Everything the browser lacks, as one difference. */
      update: Uint8Array;
    }
  | { type: "ready" };
