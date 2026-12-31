import { useQuery } from "@tanstack/react-query";
import { useState, type ReactNode } from "react";

import { parseId } from "@/api/boundary";
import { errorCode } from "@/api/errors";
import { keys } from "@/api/keys";
import { findInParts } from "@/api/list";
import { request } from "@/api/request";
import type { CommentId, ThreadState } from "@/api/types";
import { type CommentDraft, commentDraftsOf } from "@/api/comment-drafts";

import type { MarkedWords } from "@/editor";
import { Button } from "@/ui";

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

type Why = "trashed" | "no_right" | "words" | "resolved" | "thread" | "comment";

/** What there is to know of the place besides, or to do about it. */
const besides: Record<Why, string> = {
  trashed: " The page is in the trash.",
  no_right: " You can no longer comment on this page.",
  words: " Mark them again to go on.",
  resolved: " Reopen the thread to go on.",
  thread: "",
  comment: " The comment is gone.",
};

/** Of which thread an answer is said, where that is the reason. */
const ofThread = (why: Why): string => {
  switch (why) {
    case "resolved":
      return " to a thread that is resolved by now";
    case "thread":
      return " to a thread that is gone";
    case "trashed":
    case "no_right":
    case "words":
    case "comment":
      return "";
  }
};

/** What somebody did, without what became of it. */
function whatTheyDid(draft: CommentDraft, why: Why, words: ReactNode): ReactNode {
  if (changedIn(draft) !== null) return <>You changed a comment to {words}</>;
  if (isOnWords(draft.place)) {
    return <>You wrote the comment {words} on words that you had marked</>;
  }
  if (draft.thread === null) return <>You wrote the comment {words}</>;
  return (
    <>
      You wrote the answer {words}
      {ofThread(why)}
    </>
  );
}

/**
 * The sentence about a draft. One that was sent and has come back says why: nobody may read that it was not sent
 * where nobody knows, or they send it twice.
 */
function sentence(draft: CommentDraft, why: Why, refused: string | null, words: ReactNode) {
  const did = whatTheyDid(draft, why, words);
  if (refused !== null)
    return (
      <>
        {did}. {refused}
      </>
    );
  return (
    <>
      {did}, which was not {changedIn(draft) === null ? "sent" : "saved"}.{besides[why]}
    </>
  );
}

/** Why a draft has no field to be in, or `null` while it has one. */
function whyLost(draft: CommentDraft, may: LostDraftsProps["may"], now: PlaceNow): Why | null {
  if (may !== "write") return may;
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

interface WaitsProps {
  text: string;
  quote: string;
  onChange: () => void;
}

/** A comment that goes as soon as the page is saved, while its field is not on the screen. */
const Waits = ({ text, quote, onChange }: WaitsProps) => (
  <div className="mt-2 flex flex-wrap items-center gap-2 text-sm text-ink-muted">
    <p role="status" className="min-w-0 wrap-anywhere">
      Your comment “<bdi>{text}</bdi>” on “<bdi>{quote}</bdi>” is sent as soon as the page is saved.
    </p>
    <Button size="sm" onClick={onChange}>
      Change it
    </Button>
  </div>
);

export interface LostDraftsProps {
  /** Whether there is a field for a comment on this page at all, or why there is none. */
  may: "write" | "trashed" | "no_right";
  /** The comment on marked words that was begun last, and whether its field is in the panel now. */
  begun: OnWords;
  isWritten: boolean;
  /** Opens the field of a comment on marked words again. */
  onGoOn: (words: MarkedWords, draft: string) => void;
}

/**
 * What somebody typed for a comment on this page and did not send, if there is no field for it: the
 * thread or the comment was deleted, the thread was resolved, or they may not comment here any more.
 * Each stays until it is put away. While the server has not said what became of a place, nothing is
 * said of it, and of a comment that is on its way nobody says that it was not sent.
 */
export function LostDrafts({ may, begun, isWritten, onGoOn }: LostDraftsProps) {
  const { where, isOnItsWay, problemWith, waiting, takeBack } = useDesk();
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
    // What is known of the others stays while the list of places is another one.
    placeholderData: (before) => before,
    meta: { handles: "all" },
  });
  return drafts.map((draft) => {
    const { place } = draft;
    const about = waiting(place)?.about ?? null;
    if (about !== null && !(place === begun.draft && isWritten)) {
      const change = () => {
        takeBack(place);
        onGoOn(about, place);
      };
      return <Waits key={place} text={draft.text} quote={about.quote} onChange={change} />;
    }
    const why = whyLost(draft, may, now?.[place] ?? "there");
    if (why === null || (place === begun.draft && isWritten) || isOnItsWay(place)) return null;
    // Its field was closed before the server refused it, or before anybody knew what became of it.
    const refused = problemWith(place);
    return (
      <KeptComment
        key={place}
        draft={draft}
        onGone={() => setPutAway((count) => count + 1)}
        className="mt-2"
      >
        {(words) => sentence(draft, why, refused, words)}
      </KeptComment>
    );
  });
}
