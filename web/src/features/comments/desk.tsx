import { useQueryClient, type QueryClient } from "@tanstack/react-query";
import { createContext, use, useState } from "react";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { Comment, CommentId, DocAnchor, Inline, Thread, ThreadId } from "@/api/types";
import { refusals, useChange, type Refusals } from "@/features/changes";
import { dropCommentDraft, type WrittenWords } from "@/api/comment-drafts";

import type { Where } from "./queries";
import { answered, changed, isOpenHere, started } from "./store";

const P = "/api/workspaces/{workspace_id}/pages/{page_id}";
const T = `${P}/threads/{thread_id}`;

/**
 * A comment on marked words has no place that is there before it. `draft`: where its words are kept
 * while they are written and on their way. `turn` is another number each time that somebody begins,
 * by which what becomes of one comment is never said of another.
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
type Target =
  | Exclude<Place, { at: "words" }>
  | (OnWords & { between: { start: DocAnchor; end: DocAnchor } });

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

/** By which what becomes of a comment is told: its place, and on marked words which one it was. */
const rowAt = (where: Where, place: Place): string =>
  place.at === "words" ? `${place.draft}#${place.turn}` : placeName(where, place);

/** A comment on its way to the server. */
interface Sent extends Written {
  place: Target;
  /** What its field does once the server has it. */
  onSent: (made: Made) => void;
}

/** What is shown of a comment that is on its way, and where its words are kept until it has arrived. */
interface OnItsWay {
  said: Inline[];
  draft: string;
}

/** What the server made of it: a new thread, or a comment in one. */
type Made =
  | { at: "begun"; thread: Thread }
  | { at: "thread" | "comment"; thread: ThreadId; comment: Comment };

async function send(where: Where, { place, said }: Pick<Sent, "place" | "said">): Promise<Made> {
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

const TRASHED = ["page_trashed", "The page is in the trash."] as const;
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

/** Something done to a thread or to a comment that is there. */
export type Act =
  | { act: "resolve" | "reopen" | "delete"; thread: ThreadId }
  | { act: "delete-comment"; thread: ThreadId; comment: CommentId };

/** The row that an act is about: what is pale while it is on its way, and says why it failed. */
export const rowOf = (act: Act): string =>
  act.act === "delete-comment" ? act.comment : act.thread;

function perform(where: Where, act: Act): Promise<unknown> {
  const path = { ...where, thread_id: act.thread };
  switch (act.act) {
    case "resolve":
      return request(`PUT ${T}/state`, { path, body: { state: "resolved" } });
    case "reopen":
      return request(`PUT ${T}/state`, { path, body: { state: "open" } });
    case "delete":
      return request(`DELETE ${T}`, { path });
    case "delete-comment":
      return request(`DELETE ${T}/comments/{comment_id}`, {
        path: { ...path, comment_id: act.comment },
      });
  }
}

const words: Record<Act["act"], { notDone: string; done: string }> = {
  resolve: { notDone: "The thread was not resolved.", done: "Thread resolved" },
  reopen: { notDone: "The thread was not reopened.", done: "Thread reopened" },
  delete: { notDone: "The thread was not deleted.", done: "Thread deleted" },
  "delete-comment": { notDone: "The comment was not deleted.", done: "Comment deleted" },
};

const actRefusals = refusals(
  ["not_found", "It was deleted in the meantime."],
  ["forbidden", "You may not do this on this page any more."],
  TRASHED,
);

const without = <Key,>(set: ReadonlySet<Key>, key: Key): ReadonlySet<Key> => {
  const next = new Set(set);
  next.delete(key);
  return next;
};

/**
 * Every change to the comments of one page, and what the screen shows of each while it is on its
 * way: a comment that is sent is drawn pale in its place, a thread or a comment that something is
 * done to is pale where it stands. Neither is said to be done before the server has answered. A
 * refusal takes the pale thing back at once and is said in its place, with the reason: under the
 * field for a comment, in which its words are again, and at its row for anything else.
 */
export function useDeskOf(where: Where, announce: (words: string) => void) {
  const client = useQueryClient();
  const [sending, setSending] = useState<ReadonlyMap<string, OnItsWay>>(new Map());
  const [busy, setBusy] = useState<ReadonlySet<string>>(new Set());
  const asked = () =>
    client.invalidateQueries({ queryKey: keys.threads(where.workspace_id, where.page_id) });
  const nameOf = (place: Place) => rowAt(where, place);

  const sends = useChange<Sent, Made>({
    send: (sent) => send(where, sent),
    notDone: ({ place }) =>
      place.at === "comment" ? "Your comment was not changed." : "Your comment was not sent.",
    unknown: () => "We don't know if your comment was sent.",
    known: ({ place }) => sendRefusals(client, where, place),
    row: ({ place }) => nameOf(place),
    early: ({ place, said }) => {
      const name = nameOf(place);
      setSending((now) => new Map(now).set(name, { said, draft: placeName(where, place) }));
      return Promise.resolve(() => {
        setSending((now) => {
          const next = new Map(now);
          next.delete(name);
          return next;
        });
      });
    },
    done: (made, { place, words: sent, onSent }) => {
      const name = nameOf(place);
      keep(client, where, made);
      // The server has these words now. Whatever else is kept there by now was not sent.
      dropCommentDraft(placeName(where, place), sent);
      setSending((now) => {
        const next = new Map(now);
        next.delete(name);
        return next;
      });
      announce(place.at === "comment" ? "Comment changed" : "Comment sent");
      onSent(made);
    },
    settled: asked,
  });

  const acts = useChange<Act, unknown>({
    send: (act) => perform(where, act),
    notDone: ({ act }) => words[act].notDone,
    known: () => actRefusals,
    row: rowOf,
    early: (act) => {
      setBusy((now) => new Set(now).add(rowOf(act)));
      return Promise.resolve(() => setBusy((now) => without(now, rowOf(act))));
    },
    done: (_answer, { act }) => announce(words[act].done),
    // What was done shows in the lists: until they are read again, its row stays pale.
    settled: async (_answer, _error, act) => {
      try {
        await asked();
      } finally {
        setBusy((now) => without(now, rowOf(act)));
      }
    },
  });

  const failureOf = (of: typeof sends | typeof acts, row: string): string | null =>
    of.failures.find((failure) => failure.row === row)?.message ?? null;

  return {
    where,
    announce,
    /** Sends a comment from its place, and tells its field when the server has it. */
    send: (place: Target, written: Written, onSent: Sent["onSent"]) =>
      sends.mutate({ place, ...written, onSent }),
    /** What is on its way from a place, to draw pale. `null` when nothing is. */
    sending: (place: Place): Inline[] | null => sending.get(nameOf(place))?.said ?? null,
    /** Whether the words that are kept under that name are on their way: nobody says that they were not sent. */
    isOnItsWay: (draft: string): boolean =>
      [...sending.values()].some((one) => one.draft === draft),
    /** Why what was sent from a place was not taken. Its words are in the field again. */
    problem: (place: Place): string | null => failureOf(sends, nameOf(place)),
    /** Does something to a thread or a comment, with nothing asked first. */
    act: (act: Act) => acts.mutate(act),
    /** The same for a dialog that asks first, waits, and says a refusal itself. */
    acts,
    /** Whether something is being done to the thread or the comment with that id. */
    isBusy: (row: string): boolean => busy.has(row),
    /** Why what was done to that thread or comment failed. */
    failure: (row: string): string | null => failureOf(acts, row),
  };
}

export type Desk = ReturnType<typeof useDeskOf>;

const Context = createContext<Desk | null>(null);

export const DeskOf = Context;

/** The changes to the comments of the page that is shown. */
export function useDesk(): Desk {
  const desk = use(Context);
  if (desk === null) throw new Error("No comments are shown here");
  return desk;
}
