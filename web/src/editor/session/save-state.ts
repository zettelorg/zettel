import type { StorageState } from "@/api/types";

import type { UnsentText } from "./copy-offer";
import type { Phase, StopReason } from "./machine";

/** How long a change may wait for its confirmation before the page says that it is not saved. */
export const UNSAVED_AFTER = 2000;

/**
 * Why a page is apart from the server. `offline`: there is no connection. `room`: the server takes
 * no more of this account, which has too much open, until something of it is closed.
 */
export type Apart = "offline" | "room";

/**
 * What a page says about its own changes. "Saved" is said only once the server has confirmed every one
 * of them: it follows from an empty list, never from a timer or from having sent something.
 */
export type SaveState =
  /** The text is not there yet. */
  | { is: "opening" }
  | { is: "saved" }
  | { is: "saving" }
  | { is: "unsaved"; since: number; why: Apart | "storage" | "slow" }
  /**
   * Everything of its own is stored, and it is apart from the server: what others write does not
   * arrive, and "Saved" alone would not say so.
   */
  | { is: "cut_off"; why: Apart }
  /** The session has ended. The page is to read and copy, and takes no typing. */
  | { is: "signed_out" }
  /** `refused`: the server reads on and takes no change. The other reasons end the page view. */
  | { is: "stopped"; why: StopReason | "refused"; unsent: UnsentText | null };

export interface Saving {
  phase: Phase;
  /** Whether the text has been on screen. */
  shown: boolean;
  /** Whether the session has ended, and nobody has signed in since. */
  signedOut: boolean;
  /** Since when the oldest change that is not stored is on its way, or `null` when all are stored. */
  since: number | null;
  /** Since when the server has not been heard on a socket that is ready, or `null` while it is. */
  apart: number | null;
  storage: StorageState;
  now: number;
  /** Read only when it has to be said. */
  unsent: () => UnsentText | null;
}

const isRefused = (phase: Phase): boolean => phase.is === "live" && phase.writing.is === "refused";

const hasNoRoom = (phase: Phase): boolean => phase.is === "offline" && phase.waiting === "room";

/**
 * With nothing of its own to save: whether the page is in step with what others write. A connection
 * may be back in a moment, and is given two seconds. That there is no room was said by the server.
 */
function inStep({ phase, apart, now }: Saving): SaveState {
  if (hasNoRoom(phase)) return { is: "cut_off", why: "room" };
  const isCutOff = apart !== null && now - apart >= UNSAVED_AFTER;
  return isCutOff ? { is: "cut_off", why: "offline" } : { is: "saved" };
}

export function saveStateOf(saving: Saving): SaveState {
  const { phase, shown, since, storage, now, unsent } = saving;
  if (phase.is === "stopped") return { is: "stopped", why: phase.why, unsent: unsent() };
  if (!shown) return { is: "opening" };
  // Not "no connection": the connection may be fine, and waiting will not help.
  if (saving.signedOut) return { is: "signed_out" };
  if (since === null) return inStep(saving);
  if (isRefused(phase)) return { is: "stopped", why: "refused", unsent: unsent() };
  if (now - since < UNSAVED_AFTER) return { is: "saving" };
  if (phase.is !== "live")
    return { is: "unsaved", since, why: hasNoRoom(phase) ? "room" : "offline" };
  return { is: "unsaved", since, why: storage === "degraded" ? "storage" : "slow" };
}
