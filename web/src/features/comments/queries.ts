import { infiniteQueryOptions, type InfiniteData } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type {
  CommentId,
  PageId,
  ThreadId,
  ThreadList,
  ThreadState,
  ThreadWithComments,
  WorkspaceId,
} from "@/api/types";

const P = "/api/workspaces/{workspace_id}/pages/{page_id}";

/** The page whose comments are shown. */
export interface Where {
  workspace_id: WorkspaceId;
  page_id: PageId;
}

/**
 * Whatever comes of these is said where the comments are, with a way to ask again: a list that
 * cannot be read is no failure of the page, whose text stays as it is.
 */
const shownInPlace = { handles: "all" } as const;

const fromTheFirst = (): ThreadId | null => null;
const fromTheFirstComment = (): CommentId | null => null;

/** The threads of a page in one state, oldest first, as they were asked for part by part. */
export type Threads = InfiniteData<ThreadList, ThreadId | null>;

/** A thread with its comments, oldest first, part by part. */
export type WholeThread = InfiniteData<ThreadWithComments, CommentId | null>;

/**
 * The threads of a page that are open, or those that are resolved. A comment is told as a change
 * to its page (`pages_changed`), and whoever hears that asks again for everything below the page,
 * so these follow what other people write without a socket of their own.
 */
export const threadsQuery = (where: Where, state: ThreadState) =>
  infiniteQueryOptions({
    queryKey: [...keys.threads(where.workspace_id, where.page_id), state] as const,
    queryFn: ({ signal, pageParam }) =>
      request(`GET ${P}/threads`, { path: where, query: { state, after: pageParam } }, signal),
    initialPageParam: fromTheFirst(),
    getNextPageParam: ({ next }) => next,
    meta: shownInPlace,
  });

/** One thread with all that was said in it. For a thread that is gone the server says `not_found`. */
export const threadQuery = (where: Where, thread_id: ThreadId) =>
  infiniteQueryOptions({
    queryKey: [...keys.threads(where.workspace_id, where.page_id), "one", thread_id] as const,
    queryFn: ({ signal, pageParam }) =>
      request(
        `GET ${P}/threads/{thread_id}`,
        { path: { ...where, thread_id }, query: { after: pageParam } },
        signal,
      ),
    initialPageParam: fromTheFirstComment(),
    getNextPageParam: ({ next }) => next,
    retry: false,
    meta: shownInPlace,
  });
