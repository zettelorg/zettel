import { parseId } from "@/api/boundary";
import type { PageId, WorkspaceId } from "@/api/types";
import { dropDraft, keepDraft, keptDraft, partOf } from "@/lib/drafts";

/**
 * A page that was made for the note and has its title, while nobody knows that it has its text.
 * As long as there is one, saving puts the text into it and makes no second page.
 */
export interface Begun {
  workspace: WorkspaceId;
  page: PageId;
  /** The title that the page was made with. */
  title: string;
  /**
   * Every text that was sent for the page while nobody heard whether it arrived. A page that
   * holds one of them holds this note, as it was, and takes its text as it is now.
   */
  sent: string[];
}

/**
 * What somebody has typed and not saved. It is kept in this browser with every change, so that a
 * reload or a request that fails takes nothing away, and it goes with the person's data when they
 * sign out.
 */
export interface Draft {
  title: string;
  text: string;
  begun: Begun | null;
}

const NAME = "capture-draft";

export const EMPTY: Draft = { title: "", text: "", begun: null };

/** Whether there is nothing in it to save. */
export function isEmpty({ title, text, begun }: Draft): boolean {
  return begun === null && title.trim() === "" && text.trim() === "";
}

const textAt = (kept: unknown, name: string): string => {
  const value = partOf(kept, name);
  return typeof value === "string" ? value : "";
};

function begunOf(kept: unknown): Begun | null {
  const workspace = parseId("WorkspaceId", textAt(kept, "workspace"));
  const page = parseId("PageId", textAt(kept, "page"));
  if (workspace === null || page === null) return null;
  const sent = partOf(kept, "sent");
  const texts = Array.isArray(sent) ? sent.filter((text) => typeof text === "string") : [];
  return { workspace, page, title: textAt(kept, "title"), sent: texts };
}

/** The draft as it was left, read as nothing more than what it is: text that anybody can have edited. */
export function readDraft(): Draft {
  const kept = keptDraft(NAME);
  return {
    title: textAt(kept, "title"),
    text: textAt(kept, "text"),
    begun: begunOf(partOf(kept, "begun")),
  };
}

/** Keeps the draft, or forgets it once nothing is in it. */
export function writeDraft(draft: Draft): void {
  if (isEmpty(draft)) dropDraft(NAME);
  else keepDraft(NAME, draft);
}
