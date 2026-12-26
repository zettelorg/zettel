import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect } from "react";

import { timestamp } from "@/api/boundary";
import type { Favorite, PageId, RecentPage } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { favoritesQuery, recentQuery } from "@/features/tree";

import { visited } from "./visits";

/**
 * A list that is kept next to the tree. It is read here and never asked for: the workspace's
 * connection asks when it is ready and when the list changes, so showing it costs no request.
 */
export interface Kept<Entry> {
  /** `undefined` until the server has said it once, or a saved copy was read. */
  list: readonly Entry[] | undefined;
  /** The last question failed, and there is nothing to show. */
  failed: boolean;
  /** Asks again, for a screen that shows the failure. */
  retry: () => void;
}

function kept<Entry>(query: {
  data: Entry[] | undefined;
  isError: boolean;
  refetch: () => unknown;
}): Kept<Entry> {
  return {
    list: query.data,
    failed: query.isError && query.data === undefined,
    retry: () => void query.refetch(),
  };
}

/** The pages the person opened last, newest first. */
export function useRecent(): Kept<RecentPage> {
  const { id } = useWorkspace();
  return kept(useQuery({ ...recentQuery(id), enabled: false }));
}

/** The person's favourites, in their order. */
export function useFavourites(): Kept<Favorite> {
  const { id } = useWorkspace();
  return kept(useQuery({ ...favoritesQuery(id), enabled: false }));
}

/**
 * Puts the page on screen at the top of the recent pages, for as long as the caller is mounted.
 * `null` while no page is shown, or one the reader cannot open.
 */
export function useNoteVisit(page: PageId | null): void {
  const { id } = useWorkspace();
  const client = useQueryClient();
  useEffect(() => {
    if (page === null) return;
    const { queryKey } = recentQuery(id);
    client.setQueryData(queryKey, (list) => [...visited(list, page, timestamp(new Date()))]);
  }, [client, id, page]);
}
