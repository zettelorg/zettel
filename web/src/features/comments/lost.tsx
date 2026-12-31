import { useQuery } from "@tanstack/react-query";
import { useState, type ReactNode } from "react";

import { parseId } from "@/api/boundary";
import { errorCode } from "@/api/errors";
import { keys } from "@/api/keys";
import { findInParts } from "@/api/list";
import { request } from "@/api/request";
import type { CommentId } from "@/api/types";
import { type CommentDraft, commentDraftsOf } from "@/api/comment-drafts";

import { useDesk } from "./desk";
import { KeptComment } from "./kept";
import type { Where } from "./queries";

const COMMENT = "comment:";

/** The comment that a draft is a change to, or `null` for a new one. */
const changedIn = ({ place }: CommentDraft): CommentId | null =>
  place.startsWith(COMMENT) ? parseId("CommentId", place.slice(COMMENT.length)) : null;

/** Whether the thread is there, and the comment in it that is being changed. */
async function isThere(where: Where, draft: CommentDraft, signal: AbortSignal): Promise<boolean> {
  const { thread } = draft;
  // It was to begin a thread, for which there is a field on every page.
  if (thread === null) return true;
  const comment = changedIn(draft);
  try {
    const found = await findInParts(
      (after: CommentId | null) =>
        request(
          "GET /api/workspaces/{workspace_id}/pages/{page_id}/threads/{thread_id}",
          { path: { ...where, thread_id: thread }, query: { after } },
          signal,
        ),
      ({ id }) => comment === null || id === comment,
    );
    return found !== undefined;
  } catch (error) {
    if (errorCode(error) === "not_found") return false;
    throw error;
  }
}

type Why = "no_right" | "words" | "thread" | "comment";

const sentences: Record<Why, (words: ReactNode) => ReactNode> = {
  no_right: (words) => (
    <>You wrote the comment {words}, which was not sent. You can no longer comment on this page.</>
  ),
  words: (words) => (
    <>
      You wrote the comment {words} on words that you had marked, which was not sent. Mark them
      again to go on.
    </>
  ),
  thread: (words) => (
    <>You wrote the answer {words} to a thread that is gone, which was not sent.</>
  ),
  comment: (words) => (
    <>You changed a comment to {words}, which was not saved. The comment is gone.</>
  ),
};

/** Why a draft has no field to be in, or `null` while it has one. */
function whyLost(draft: CommentDraft, writes: boolean, isGone: boolean): Why | null {
  if (!writes) return "no_right";
  if (draft.place.startsWith("words:")) return "words";
  if (!isGone) return null;
  return changedIn(draft) === null ? "thread" : "comment";
}

export interface LostDraftsProps {
  /** Whether there is a field for a comment on this page at all. */
  writes: boolean;
  /** Words of the text are being commented on now: what is kept for that is in its field. */
  onWords: boolean;
}

/**
 * What somebody typed for a comment on this page and did not send, if its place is gone: the
 * thread or the comment was deleted, or they may not comment here any more. Each stays until it is
 * put away. While the server has not said that a place is gone, nothing is said of it.
 */
export function LostDrafts({ writes, onWords }: LostDraftsProps) {
  const { where } = useDesk();
  const [, setPutAway] = useState(0);
  const drafts = commentDraftsOf(where.page_id);
  const places = drafts.map(({ place }) => place);
  // Below the page, so that it is asked again whenever something of its comments changes.
  const { data: gone } = useQuery({
    queryKey: [...keys.threads(where.workspace_id, where.page_id), "drafts", places],
    queryFn: async ({ signal }) => {
      const there = await Promise.all(drafts.map((draft) => isThere(where, draft, signal)));
      return places.filter((_, at) => there[at] === false);
    },
    enabled: drafts.length > 0,
    meta: { handles: "all" },
  });
  return drafts.map((draft) => {
    const why = whyLost(draft, writes, gone?.includes(draft.place) === true);
    if (why === null || (why === "words" && onWords)) return null;
    return (
      <KeptComment
        key={draft.place}
        draft={draft}
        onGone={() => setPutAway((count) => count + 1)}
        className="mt-2"
      >
        {sentences[why]}
      </KeptComment>
    );
  });
}
