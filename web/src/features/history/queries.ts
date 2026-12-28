import { infiniteQueryOptions, queryOptions } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { CompareWith, PageId, PageVersion, VersionId, WorkspaceId } from "@/api/types";

const P = "/api/workspaces/{workspace_id}/pages/{page_id}";

/** The page whose history is shown. */
export interface Where {
  workspace_id: WorkspaceId;
  page_id: PageId;
}

/** Nothing comes before the newest versions. */
const fromTheTop = (): PageVersion | null => null;

/**
 * Whatever comes of these the dialog says itself, in the place where the answer would have been:
 * a version that is gone and a page that can no longer be changed are no failures of the app.
 */
const shownInPlace = { handles: "all" } as const;

/**
 * The versions that are kept of a page, newest first, in parts. Nothing announces a new one, so
 * they are read again whenever the dialog opens, and after a rename or a restore.
 */
export const versionsQuery = (where: Where) =>
  infiniteQueryOptions({
    queryKey: keys.versions(where.workspace_id, where.page_id),
    queryFn: ({ signal, pageParam }) =>
      request(`GET ${P}/versions`, { path: where, query: { before: pageParam } }, signal),
    initialPageParam: fromTheTop(),
    // The place where a part ends is sent back as it came.
    getNextPageParam: ({ next }) => next,
    select: ({ pages }) => pages.flatMap((part) => part.versions),
    refetchOnMount: "always",
    meta: shownInPlace,
  });

/**
 * What is different between a version and the one before it, or the page now: every block to
 * draw, each with what became of it. The server compares, by the rule that a restore uses.
 */
export const changesQuery = (where: Where, version_id: VersionId, compared: CompareWith) =>
  queryOptions({
    queryKey: keys.versionChanges(where.workspace_id, where.page_id, version_id, compared),
    queryFn: ({ signal }) =>
      request(
        `GET ${P}/versions/{version_id}/changes`,
        { path: { ...where, version_id }, query: { with: compared } },
        signal,
      ),
    // The page goes on changing, and the version before this one may be thinned out.
    refetchOnMount: "always",
    meta: shownInPlace,
  });

/** The text of the page as it is now, for a page that has no version to compare it with. */
export const pageTextQuery = (where: Where) =>
  queryOptions({
    queryKey: keys.pageText(where.workspace_id, where.page_id),
    queryFn: ({ signal }) => request(`GET ${P}/body`, { path: where }, signal),
    refetchOnMount: "always",
    meta: shownInPlace,
  });
