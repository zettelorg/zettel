import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef } from "react";

import { request } from "@/api/request";
import type { PageId, WorkspaceId } from "@/api/types";
import { recentQuery } from "@/features/tree";

const unseen = () => undefined;

/**
 * Tells the server that the page was opened, once for each time it is: for the list of pages the
 * person used last. Nothing waits for it and nobody hears of its failure. A page that cannot be
 * opened is refused there, like everything else about it. When the server has it, the list is
 * asked for again, because no event tells of a visit.
 */
export function useVisit(workspace: WorkspaceId, page: PageId): void {
  const client = useQueryClient();
  const told = useRef<PageId | null>(null);
  useEffect(() => {
    if (told.current === page) return;
    told.current = page;
    request("PUT /api/workspaces/{workspace_id}/pages/{page_id}/visit", {
      path: { workspace_id: workspace, page_id: page },
    })
      .then(() => client.query({ ...recentQuery(workspace), staleTime: 0 }))
      .catch(unseen);
  }, [client, workspace, page]);
}
