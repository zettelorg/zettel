import type { StorageState } from "@/api/types";

import type { UnsentText } from "./copy-offer";
import type { Phase, StopReason } from "./machine";

/** How long a change may wait for its confirmation before the page says that it is not saved. */
export const UNSAVED_AFTER = 2000;

/**
 * What a page says about its own changes. "Saved" is said only once the server has confirmed every one
 * of them: it follows from an empty list, never from a timer or from having sent something.
 */
export type SaveState =
  /** The text is not there yet. */
  | { is: "opening" }
  | { is: "saved" }
  | { is: "saving" }
  | { is: "unsaved"; since: number; why: "offline" | "storage" | "slow" }
  /** `refused`: the server reads on and takes no change. The other reasons end the page view. */
  | { is: "stopped"; why: StopReason | "refused"; unsent: UnsentText | null };

export interface Saving {
  phase: Phase;
  /** Whether the text has been on screen. */
  shown: boolean;
  /** When the oldest change was made that is not stored, or `null` when all are. */
  since: number | null;
  storage: StorageState;
  now: number;
  /** Read only when it has to be said. */
  unsent: () => UnsentText | null;
}

const isRefused = (phase: Phase): boolean => phase.is === "live" && phase.writing.is === "refused";

export function saveStateOf({ phase, shown, since, storage, now, unsent }: Saving): SaveState {
  if (phase.is === "stopped") return { is: "stopped", why: phase.why, unsent: unsent() };
  if (!shown) return { is: "opening" };
  if (since === null) return { is: "saved" };
  if (isRefused(phase)) return { is: "stopped", why: "refused", unsent: unsent() };
  if (now - since < UNSAVED_AFTER) return { is: "saving" };
  if (phase.is !== "live") return { is: "unsaved", since, why: "offline" };
  return { is: "unsaved", since, why: storage === "degraded" ? "storage" : "slow" };
}
