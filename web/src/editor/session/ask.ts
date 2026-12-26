import { request } from "@/api/request";
import type { PageId, WorkspaceId } from "@/api/types";
import { whyRefused } from "@/api/why-refused";

import type { PageAnswer } from "./machine";

/** Asks for the page itself, when its socket keeps closing without a reason. */
export const askPage = (workspace: WorkspaceId, page: PageId): Promise<PageAnswer> =>
  whyRefused(() =>
    request("GET /api/workspaces/{workspace_id}/pages/{page_id}", {
      path: { workspace_id: workspace, page_id: page },
    }),
  );
