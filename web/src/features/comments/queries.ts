import type {
  DefaultError,
  InfiniteData,
  QueryKey,
  UseInfiniteQueryOptions,
} from "@tanstack/react-query";

import { useMemo } from "react";

import { keys } from "@/api/keys";
import { nextPart } from "@/api/list";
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
import { useWorkspace } from "@/app/session";

const P = "/api/workspaces/{workspace_id}/pages/{page_id}";

/** The page whose comments are shown. */
export interface Where {
  workspace_id: WorkspaceId;
  page_id: PageId;
}

/** The page whose comments are shown, as the routes name it. */
export function useWhere(page: PageId): Where {
  const { id } = useWorkspace();
  return useMemo(() => ({ workspace_id: id, page_id: page }), [id, page]);
}

/**
 * Whatever comes of these is said where the comments are, with a way to ask again: a list that
 * cannot be read is no failure of the page, whose text stays as it is.
 */
const shownInPlace = { handles: "all" } as const;

/**
 * What `useInfiniteQuery` takes for a list that is read part by part, each from where the one
 * before it ended. Written out here and not made with `infiniteQueryOptions`: the line under the
 * title of every page asks with these, and that function is in the file of what readers of blocks
 * share (`vite.config.ts`), which every page would fetch for it.
 */
type InParts<Part, After> = UseInfiniteQueryOptions<
  Part,
  DefaultError,
  InfiniteData<Part, After | null>,
  QueryKey,
  After | null
>;

/** The threads of a page in one state, oldest first, as they were asked for part by part. */
export type Threads = InfiniteData<ThreadList, ThreadId | null>;

/** A thread with its comments, oldest first, part by part. */
export type WholeThread = InfiniteData<ThreadWithComments, CommentId | null>;

/**
 * The threads of a page that are open, or those that are resolved. A comment is told as a change
 * to its page (`pages_changed`), and whoever hears that asks again for everything below the page,
 * so these follow what other people write without a socket of their own.
 */
export const threadsQuery = (where: Where, state: ThreadState): InParts<ThreadList, ThreadId> => ({
  queryKey: [...keys.threads(where.workspace_id, where.page_id), state],
  queryFn: ({ signal, pageParam }) =>
    request(`GET ${P}/threads`, { path: where, query: { state, after: pageParam } }, signal),
  initialPageParam: null,
  getNextPageParam: nextPart,
  meta: shownInPlace,
});

/** One thread with all that was said in it. For a thread that is gone the server says `not_found`. */
export const threadQuery = (
  where: Where,
  thread_id: ThreadId,
): InParts<ThreadWithComments, CommentId> => ({
  queryKey: [...keys.threads(where.workspace_id, where.page_id), "one", thread_id],
  queryFn: ({ signal, pageParam }) =>
    request(
      `GET ${P}/threads/{thread_id}`,
      { path: { ...where, thread_id }, query: { after: pageParam } },
      signal,
    ),
  initialPageParam: null,
  getNextPageParam: nextPart,
  retry: false,
  meta: shownInPlace,
});
