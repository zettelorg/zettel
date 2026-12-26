import { behaviourOf, errorCode } from "@/api/errors";
import { request } from "@/api/request";
import type { PageId, WorkspaceId } from "@/api/types";

import type { PageAnswer } from "./machine";

/**
 * Asks for the page itself. A browser hides why a socket was refused, and the answer to an ordinary
 * request says it: the session ended, the page is gone, or its text cannot be read.
 */
export async function askPage(workspace: WorkspaceId, page: PageId): Promise<PageAnswer> {
  try {
    await request("GET /api/workspaces/{workspace_id}/pages/{page_id}", {
      path: { workspace_id: workspace, page_id: page },
    });
    return "there";
  } catch (error) {
    if (errorCode(error) === "page_damaged") return "damaged";
    const behaviour = behaviourOf(error);
    if (behaviour === "sign_in") return "signed_out";
    return behaviour === "page" ? "missing" : "unknown";
  }
}
