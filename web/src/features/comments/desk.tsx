import { useQueryClient } from "@tanstack/react-query";
import { createContext, use, useState, useSyncExternalStore } from "react";

import { hasCommentDraft } from "@/api/comment-drafts";
import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { CommentId, Inline, ThreadId } from "@/api/types";
import type { MarkedWords } from "@/editor";
import { refusals, useChange } from "@/features/changes";

import { isAsSent, outbox, type Posted } from "./outbox";
import type { Where } from "./queries";
import { inOrder, type Made, type Place, placeName, post, TRASHED, type Written } from "./sending";

export { type OnWords, type Place, placeName, type Written } from "./sending";

const T = "/api/workspaces/{workspace_id}/pages/{page_id}/threads/{thread_id}";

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
  const posted = useSyncExternalStore(outbox.subscribe, outbox.all);
  const [busy, setBusy] = useState<ReadonlySet<string>>(new Set());
  const asked = () =>
    client.invalidateQueries({ queryKey: keys.threads(where.workspace_id, where.page_id) });
  const nameOf = (place: Place) => placeName(where, place);

  const of = (draft: string) => posted.find((one) => one.draft === draft);
  const standing = (draft: string) => of(draft)?.standing.is ?? null;
  const refusedWith = (draft: string): string | null => {
    const one = of(draft)?.standing;
    return one?.is === "refused" && hasCommentDraft(draft) ? one.why : null;
  };

  const acts = useChange<Act, unknown>({
    send: (act) => perform(where, act),
    notDone: ({ act }) => words[act].notDone,
    known: () => actRefusals,
    row: rowOf,
    scope: inOrder(where),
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

  return {
    where,
    announce,
    /** Sends a comment from its place, and tells its field when the server has it. */
    send: (
      place: Place,
      written: Written,
      onSent: (made: Made) => void,
      about: MarkedWords | null = null,
    ) => {
      const sent = (made: Made) => {
        announce(place.at === "comment" ? "Comment changed" : "Comment sent");
        onSent(made);
      };
      post({ client, where, place, written, about, onSent: sent });
    },
    /** What is on its way from a place, to draw pale. `null` when nothing is. */
    sending: (place: Place): Inline[] | null => {
      const one = of(nameOf(place));
      return one?.standing.is === "sending" ? one.said : null;
    },
    /** The comments on marked words that go as soon as the page is saved, by the names of their drafts. */
    waiting: (draft: string): Posted | null =>
      standing(draft) === "waiting" ? (of(draft) ?? null) : null,
    /** Goes on writing in one that waits. */
    takeBack: outbox.takeBack,
    /** Whether the words that are kept under that name are sent, or will be: nobody says that they were not. */
    isOnItsWay: (draft: string): boolean => ["waiting", "sending"].includes(standing(draft) ?? ""),
    /** Why what was sent from a place was not taken. Its words are in the field again. */
    problem: (place: Place): string | null => refusedWith(nameOf(place)),
    /** The same of the words that are kept under that name, for whoever shows them without their field: others that were
     * typed since have not been sent. */
    problemWith: (draft: string): string | null => {
      const one = of(draft);
      return one && isAsSent(one) ? refusedWith(draft) : null;
    },
    /** Does something to a thread or a comment, with nothing asked first. */
    act: (act: Act) => acts.mutate(act),
    /** The same for a dialog that asks first, waits, and says a refusal itself. */
    acts,
    /** Whether something is being done to the thread or the comment with that id. */
    isBusy: (row: string): boolean => busy.has(row),
    /** Why what was done to that thread or comment failed. */
    failure: (row: string): string | null =>
      acts.failures.find((failure) => failure.row === row)?.message ?? null,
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
