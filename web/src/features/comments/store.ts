import type { QueryClient } from "@tanstack/react-query";

import type { Comment, Thread, ThreadId, ThreadState } from "@/api/types";

import { threadQuery, threadsQuery, type Threads, type WholeThread, type Where } from "./queries";

/**
 * What an answer of the server changes in the lists that this browser holds, so that a comment is
 * where it belongs as soon as the server has it. The lists are asked for again right after, and
 * what they say then stands: this only bridges the moment until they do.
 */

/** Every thread of a list, changed or taken out (`null`). */
function eachThread(
  client: QueryClient,
  where: Where,
  state: ThreadState,
  change: (thread: Thread) => Thread | null,
): void {
  client.setQueryData<Threads>(threadsQuery(where, state).queryKey, (list) =>
    list === undefined
      ? list
      : {
          ...list,
          pages: list.pages.map((part) => ({
            ...part,
            threads: part.threads.flatMap((thread) => change(thread) ?? []),
          })),
        },
  );
}

/** One thread that is read whole, changed. */
function wholeThread(
  client: QueryClient,
  where: Where,
  thread: ThreadId,
  change: (whole: WholeThread) => WholeThread,
): void {
  client.setQueryData<WholeThread>(threadQuery(where, thread).queryKey, (whole) =>
    whole === undefined ? whole : change(whole),
  );
}

const has = (list: Threads, id: ThreadId): boolean =>
  list.pages.some((part) => part.threads.some((thread) => thread.id === id));

/** A thread that was started is the last of the open ones, if the list is read to its end. */
export function started(client: QueryClient, where: Where, thread: Thread): void {
  client.setQueryData<Threads>(threadsQuery(where, "open").queryKey, (list) => {
    const last = list?.pages.at(-1);
    if (list === undefined || last?.next !== null || has(list, thread.id)) {
      return list;
    }
    const end = { ...last, threads: [...last.threads, thread] };
    return { ...list, pages: [...list.pages.slice(0, -1), end] };
  });
}

/** The comments of a part with one more at its end, unless it is there or more parts follow. */
function withComment(whole: WholeThread, comment: Comment): WholeThread {
  const last = whole.pages.at(-1);
  const isThere = whole.pages.some((part) => part.comments.some(({ id }) => id === comment.id));
  if (last?.next !== null || isThere) return whole;
  const end = { ...last, comments: [...last.comments, comment] };
  return { ...whole, pages: [...whole.pages.slice(0, -1), end] };
}

/** An answer is the last comment of its thread. */
export function answered(
  client: QueryClient,
  where: Where,
  thread: ThreadId,
  comment: Comment,
): void {
  const isKnown = (one: Thread) => one.last?.id === comment.id || one.first.id === comment.id;
  eachThread(client, where, "open", (one) =>
    one.id !== thread || isKnown(one) ? one : { ...one, replies: one.replies + 1, last: comment },
  );
  wholeThread(client, where, thread, (whole) => withComment(whole, comment));
}

/** A comment that was changed says its new words wherever it is shown. */
export function changed(
  client: QueryClient,
  where: Where,
  thread: ThreadId,
  comment: Comment,
): void {
  const now = (one: Comment): Comment => (one.id === comment.id ? comment : one);
  for (const state of ["open", "resolved"] as const) {
    eachThread(client, where, state, (one) =>
      one.id === thread
        ? { ...one, first: now(one.first), last: one.last === null ? null : now(one.last) }
        : one,
    );
  }
  wholeThread(client, where, thread, (whole) => ({
    ...whole,
    pages: whole.pages.map((part) => ({ ...part, comments: part.comments.map(now) })),
  }));
}

/** Whether the thread is among the open ones that this browser holds. */
export function isOpenHere(client: QueryClient, where: Where, thread: ThreadId): boolean {
  const list = client.getQueryData<Threads>(threadsQuery(where, "open").queryKey);
  return list !== undefined && has(list, thread);
}
