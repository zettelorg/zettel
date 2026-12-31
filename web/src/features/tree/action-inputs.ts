import type { PagePlace } from "@/api/place";
import type { AccessChangeConsent, PageId, PageKind, PageTitle, PublicConsent } from "@/api/types";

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
