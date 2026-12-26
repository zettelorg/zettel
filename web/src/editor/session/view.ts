import type { PageSocket, PageSocketHandlers } from "@/api/page-socket";
import type { AccessLevel, PageId, PresentPerson, WorkspaceId } from "@/api/types";

import type { CopyOffer } from "./copy-offer";
import type { Body } from "./document";
import type { PageAnswer, Phase } from "./machine";
import type { SaveState } from "./save-state";

export type Connect = (workspace: WorkspaceId, page: PageId, on: PageSocketHandlers) => PageSocket;

/** What a session needs from outside, and tells it. */
export interface SessionHooks {
  connect: Connect;
  /** Asks the server for the page, when its socket keeps closing without a reason. */
  ask: () => Promise<PageAnswer>;
  /** Shows text for copying until the person closes it. */
  offer: (offer: Omit<CopyOffer, "id">) => void;
  /** The server has said that the session is over. */
  signedOut: () => void;
}

/**
 * Whether `body` takes typing. `held`: it was given up a moment ago and is shown until the next one
 * has its text. What is typed into it is typed again into that one, or put on offer.
 */
export type Typing = "open" | "held" | "closed";

/** A page view as whoever draws it sees it. A new object whenever something in it has changed. */
export interface View {
  /** The document to show, or `null` while there is no text to show. */
  body: Body | null;
  typing: Typing;
  level: AccessLevel | null;
  save: SaveState;
  phase: Phase;
  present: readonly PresentPerson[];
}
