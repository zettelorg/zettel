import type { QueryClient } from "@tanstack/react-query";

import type { PagePlace } from "@/api/place";
import type {
  AccessChangeConsent,
  PageId,
  PageKind,
  PageNode,
  PageTitle,
  PublicConsent,
  WorkspaceId,
} from "@/api/types";

import type { TreeStore } from "./store";
import type { UnsavedTitle } from "./unsaved-titles";

/** What the changes to the pages are asked for with, and what the person is asked about them. */

export interface CreateInput extends PagePlace {
  /** What the page is called from the start. Without it the page has no title yet. */
  title?: PageTitle | undefined;
  /** A database is a page as well. Its rows are the pages in it. */
  kind?: PageKind | undefined;
}

export type RenameInput = UnsavedTitle & { page: PageId };

export interface MoveInput extends PagePlace {
  page: PageId;
}

/**
 * What the person has agreed to about a move. The server asks for each by refusing the move
 * without it, and does nothing until it has both that it needs.
 */
export interface MoveConsent {
  /** Other people can open the page where it goes. */
  access_change: AccessChangeConsent;
  /** A public link shows the page where it goes. */
  public: PublicConsent;
}

/** Moves that the server refused because the person has to agree to something first. */
export interface MoveQuestion {
  /** One, or those that were sent together: they are asked about once, and all go to one place. */
  moves: readonly MoveInput[];
  /** All pages that were sent together with these, in the order that they are to stand in. */
  batch: readonly PageId[];
  /** What is asked now. */
  about: keyof MoveConsent;
  /** What was agreed to before this was asked. */
  agreed: MoveConsent;
}

/** What the actions need of the app around them. */
export interface ActionContext {
  client: QueryClient;
  workspace: WorkspaceId;
  store: TreeStore;
  /** A page was made and is to be shown. */
  opened: (node: PageNode) => void;
  /** A move needs the person's consent first: to who can open the page then, or to it being public. */
  ask: (question: MoveQuestion) => void;
  /**
   * The server refused a change: it was not made, and this is why. `typed` is the title that the
   * person had typed for it, or `null` for a change without one: it is shown with the reason.
   */
  refused: (error: unknown, typed: PageTitle | null) => void;
  /**
   * No answer came to a change, or none that says what happened: it may have been made. The tree
   * is being read again, and the person is told to look before doing anything else. `typed`: as for
   * `refused`.
   */
  lost: (error: unknown, typed: PageTitle | null) => void;
}

/**
 * One kind of change to the pages. `mutate` sends it and leaves a failure to whoever shows
 * failures: the change is undone on screen, and a toast or a dialog says why. `mutateAsync` is for
 * a caller that goes on with the answer, and has to catch.
 */
export interface TreeAction<Input, Output> {
  mutate: (input: Input) => void;
  mutateAsync: (input: Input) => Promise<Output>;
}
