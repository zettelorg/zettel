import type { QueryClient } from "@tanstack/react-query";

import { behaviourOf } from "@/api/errors";
import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { Comment, CommentId, Inline, Thread, ThreadId } from "@/api/types";
import { commentDraftsOf, dropCommentDraft, type WrittenWords } from "@/api/comment-drafts";
import type { MarkedWords } from "@/editor";
import { couldNotAsk, outcomeWords, refusals, type Refusals } from "@/features/changes";

import { type Between, outbox } from "./outbox";
import type { Where } from "./queries";
import { answered, changed, isOpenHere, started } from "./store";

const P = "/api/workspaces/{workspace_id}/pages/{page_id}";
const T = `${P}/threads/{thread_id}`;

/**
 * A comment on marked words has no place that is there before it. `draft`: where its words are kept
 * while they are written and on their way, a name that no other comment gets. By it is told what
 * becomes of the comment, whichever was begun last. `turn` is another number each time that somebody begins.
 */
export interface OnWords {
  at: "words";
  draft: string;
  turn: number;
}

/** A comment as its field gave it: what the server is sent, and what was in the field then. */
export interface Written {
  said: Inline[];
  words: WrittenWords;
}

/**
 * Where a comment is written: the page or some words of it for a new thread, a thread for an
 * answer, a comment to change it.
 */
export type Place =
  | { at: "page" }
  | OnWords
  | { at: "thread"; thread: ThreadId }
  | { at: "comment"; thread: ThreadId; comment: CommentId };

/** The same for the server, which has to know which words. */
type Target = Exclude<Place, { at: "words" }> | (OnWords & { between: Between });

/** The name of a place, by which its words are kept. */
export function placeName({ page_id }: Where, place: Place): string {
  switch (place.at) {
    case "page":
      return `page:${page_id}`;
    case "words":
      return place.draft;
    case "thread":
      return `thread:${place.thread}`;
    case "comment":
      return `comment:${place.comment}`;
  }
}

/** What the server made of it: a new thread, or a comment in one. */
export type Made =
  | { at: "begun"; thread: Thread }
  | { at: "thread" | "comment"; thread: ThreadId; comment: Comment };

async function send(where: Where, place: Target, said: Inline[]): Promise<Made> {
  const body = { text: said };
  switch (place.at) {
    case "page":
    case "words": {
      const about = place.at === "words" ? place.between : {};
      const thread = await request(`POST ${P}/threads`, {
        path: where,
        body: { ...about, ...body },
      });
      return { at: "begun", thread };
    }
    case "thread": {
      const path = { ...where, thread_id: place.thread };
      const comment = await request(`POST ${T}/comments`, { path, body });
      return { at: "thread", thread: place.thread, comment };
    }
    case "comment": {
      const path = { ...where, thread_id: place.thread, comment_id: place.comment };
      const { comment } = await request(`PUT ${T}/comments/{comment_id}`, { path, body });
      return { at: "comment", thread: place.thread, comment };
    }
  }
}

/** Puts what the server made where it belongs, before the lists are asked for again. */
function keep(client: QueryClient, where: Where, made: Made): void {
  switch (made.at) {
    case "begun":
      started(client, where, made.thread);
      break;
    case "thread":
      answered(client, where, made.thread, made.comment);
      break;
    case "comment":
      changed(client, where, made.thread, made.comment);
      break;
  }
}

export const TRASHED = ["page_trashed", "The page is in the trash."] as const;
const FORBIDDEN = ["forbidden", "You can no longer comment on this page."] as const;

/**
 * Why a comment was not taken, in the words of the place it was written at. The server says
 * `conflict` both for a thread that is full and for one that was resolved meanwhile: by the time
 * this is asked the lists were read again, and they tell which it was.
 */
function sendRefusals(client: QueryClient, where: Where, place: Place): Refusals {
  switch (place.at) {
    case "page":
      return refusals(
        ["conflict", "This page has as many threads as a page can have. Answer in one of them."],
        FORBIDDEN,
        TRASHED,
      );
    case "words":
      return refusals(
        [
          "conflict",
          "These words are being changed, or have as many comments as they can have. Mark them again, or others.",
        ],
        ["bad_request", "These words take no comment. Mark less text, and none that is code."],
        FORBIDDEN,
        TRASHED,
      );
    case "thread":
      return refusals(
        [
          "conflict",
          isOpenHere(client, where, place.thread)
            ? "This thread is full. Start a new one."
            : "This thread was resolved. Reopen it to answer.",
        ],
        ["not_found", "This thread was deleted."],
        FORBIDDEN,
        TRASHED,
      );
    case "comment":
      return refusals(
        ["not_found", "This comment was deleted."],
        ["forbidden", "Only whoever wrote a comment can change it."],
        TRASHED,
      );
  }
}

/** By which everything that is done to the comments of a page goes out one after the other. */
export const inOrder = ({ workspace_id, page_id }: Where): string =>
  `comments ${workspace_id} ${page_id}`;

export interface Posting {
  client: QueryClient;
  where: Where;
  place: Place;
  written: Written;
  /** The words that it is about, for a comment on marked words. */
  about: MarkedWords | null;
  /** The server has it. Whoever sent it can be somewhere else by then. */
  onSent: (made: Made) => void;
}

/** Why it was not taken, or `null` if it was, or if the person has to sign in first. */
async function deliver(posting: Posting, target: Target): Promise<string | null> {
  const { client, where, place, written, onSent } = posting;
  const asked = () => {
    const { workspace_id, page_id } = where;
    return client.invalidateQueries({ queryKey: keys.threads(workspace_id, page_id) });
  };
  const mutation = client.getMutationCache().build<Made, Error, undefined, unknown>(client, {
    mutationFn: () => send(where, target, written.said),
    // An answer and a "Resolve" behind it, or two changes of one comment, never overtake each other.
    scope: { id: inOrder(where) },
    meta: { handles: "form" },
  });
  const since = Date.now();
  try {
    const made = await mutation.execute(undefined);
    keep(client, where, made);
    // The server has these words now. Whatever else is kept there by now was not sent.
    dropCommentDraft(placeName(where, place), written.words);
    void asked();
    onSent(made);
    return null;
  } catch (error) {
    // The lists say by then whether the thread is full, or was resolved.
    await asked();
    if (behaviourOf(error) === "sign_in") return null;
    const isChange = place.at === "comment";
    const words = {
      notDone: isChange ? "Your comment was not changed." : "Your comment was not sent.",
      unknown: "We don't know if your comment was sent.",
      known: sendRefusals(client, where, place),
    };
    return outcomeWords(error, words, couldNotAsk(client, since));
  }
}

/** Sends a comment from its place, whatever the screen shows until the server has it. */
export function post(posting: Posting): void {
  const { where, place, written, about } = posting;
  const draft = placeName(where, place);
  const go = (between: Between | null): Promise<string | null> => {
    if (place.at !== "words") return deliver(posting, place);
    // The outbox sends one about words only with their places.
    return between ? deliver(posting, { ...place, between }) : Promise.resolve(null);
  };
  const text = commentDraftsOf(where.page_id).find((kept) => kept.place === draft)?.text ?? "";
  outbox.post({
    page: where.page_id,
    draft,
    said: written.said,
    words: written.words,
    about,
    text,
    go,
  });
}
