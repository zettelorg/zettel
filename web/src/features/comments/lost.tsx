import { useQuery } from "@tanstack/react-query";
import { useState, type ReactNode } from "react";

import { parseId } from "@/api/boundary";
import { errorCode } from "@/api/errors";
import { keys } from "@/api/keys";
import { findInParts } from "@/api/list";
import { request } from "@/api/request";
import type { CommentId, ThreadState } from "@/api/types";
import { type CommentDraft, commentDraftsOf } from "@/api/comment-drafts";

import { isOnWords } from "./begun";
import { type OnWords, useDesk } from "./desk";
import { KeptComment } from "./kept";
import type { Where } from "./queries";

const COMMENT = "comment:";

/** The comment that a draft is a change to, or `null` for a new one. */
const changedIn = ({ place }: CommentDraft): CommentId | null =>
  place.startsWith(COMMENT) ? parseId("CommentId", place.slice(COMMENT.length)) : null;

/** How the place of a draft is: there to go on, there but closed, or deleted. */
type PlaceNow = "there" | "resolved" | "gone";

async function placeNow(where: Where, draft: CommentDraft, signal: AbortSignal): Promise<PlaceNow> {
  const { thread } = draft;
  // It was to begin a thread, for which there is a field on every page.
  if (thread === null) return "there";
  const comment = changedIn(draft);
  const states: ThreadState[] = [];
  try {
    const found = await findInParts(
      async (after: CommentId | null) => {
        const part = await request(
          "GET /api/workspaces/{workspace_id}/pages/{page_id}/threads/{thread_id}",
          { path: { ...where, thread_id: thread }, query: { after } },
          signal,
        );
        states.push(part.thread.status.state);
        return part;
      },
      ({ id }) => comment === null || id === comment,
    );
    if (found === undefined) return "gone";
    // A comment is changed in a resolved thread too. Nobody answers in one.
    return comment === null && states.at(-1) === "resolved" ? "resolved" : "there";
  } catch (error) {
    if (errorCode(error) === "not_found") return "gone";
    throw error;
  }
}

type Why = "no_right" | "words" | "resolved" | "thread" | "comment";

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
  resolved: (words) => (
    <>
      You wrote the answer {words} to a thread that is resolved by now, which was not sent. Reopen
      the thread to go on.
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
function whyLost(draft: CommentDraft, writes: boolean, now: PlaceNow): Why | null {
  if (!writes) return "no_right";
  if (isOnWords(draft.place)) return "words";
  switch (now) {
    case "there":
      return null;
    case "resolved":
      return "resolved";
    case "gone":
      return changedIn(draft) === null ? "thread" : "comment";
  }
}

export interface LostDraftsProps {
  /** Whether there is a field for a comment on this page at all. */
  writes: boolean;
  /** The comment on marked words that was begun last, and whether its field is in the panel now. */
  begun: OnWords;
  isWritten: boolean;
}

/**
 * What somebody typed for a comment on this page and did not send, if there is no field for it: the
 * thread or the comment was deleted, the thread was resolved, or they may not comment here any more.
 * Each stays until it is put away. While the server has not said what became of a place, nothing is
 * said of it, and of a comment that is on its way nobody says that it was not sent.
 */
export function LostDrafts({ writes, begun, isWritten }: LostDraftsProps) {
  const { where, isOnItsWay, problem } = useDesk();
  const [, setPutAway] = useState(0);
  const drafts = commentDraftsOf(where.page_id);
  const places = drafts.map(({ place }) => place);
  // Below the page, so that it is asked again whenever something of its comments changes.
  const { data: now } = useQuery({
    queryKey: [...keys.threads(where.workspace_id, where.page_id), "drafts", places],
    queryFn: async ({ signal }) =>
      Object.fromEntries(
        await Promise.all(
          drafts.map(async (draft) => [draft.place, await placeNow(where, draft, signal)] as const),
        ),
      ),
    enabled: drafts.length > 0,
    meta: { handles: "all" },
  });
  return drafts.map((draft) => {
    const { place } = draft;
    const why = whyLost(draft, writes, now?.[place] ?? "there");
    const isBegun = place === begun.draft;
    if (why === null || (isBegun && isWritten) || isOnItsWay(place)) return null;
    // Its field was closed before the server refused it, or before anybody knew what became of it.
    const refused = isBegun ? problem(begun) : null;
    return (
      <KeptComment
        key={place}
        draft={draft}
        onGone={() => setPutAway((count) => count + 1)}
        className="mt-2"
      >
        {refused === null
          ? sentences[why]
          : (words) => (
              <>
                You wrote the comment {words} on words that you had marked. {refused}
              </>
            )}
      </KeptComment>
    );
  });
}
