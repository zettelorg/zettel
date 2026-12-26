import { errorCode, errorMessage } from "@/api/errors";
import { request } from "@/api/request";
import { routeUrl } from "@/api/route";
import type { FileId, FileList, PageId, StoredFile, WorkspaceId } from "@/api/types";
import { uploadFile } from "@/api/upload";
import { showToast } from "@/ui";

import { plainName } from "./names";
import type { FileStore } from "./store";

/** Failures that are about the workspace, not about this one file: they are said at the window's edge. */
const LOUD = new Set(["quota_exceeded", "payload_too_large"]);

/** The files of a page on the server. */
export function pageFiles(workspace: WorkspaceId, page: PageId): FileStore {
  const path = { workspace_id: workspace, page_id: page };
  return {
    page,
    url: (file, disposition) =>
      routeUrl("GET /api/workspaces/{workspace_id}/pages/{page_id}/files/{file_id}", {
        path: { ...path, file_id: file },
        query: { disposition },
      }).url,
    upload: async (file, on, signal) => {
      try {
        return await uploadFile(workspace, page, file, on, signal);
      } catch (error) {
        const code = errorCode(error);
        if (code !== null && LOUD.has(code)) {
          showToast({
            title: `${plainName(file.name)} was not uploaded`,
            description: errorMessage(error),
            tone: "danger",
          });
        }
        throw error;
      }
    },
    list: async () => {
      const files: StoredFile[] = [];
      let after: FileId | null = null;
      do {
        // Each part names the file that the next one starts after.
        const part: FileList = await request(
          "GET /api/workspaces/{workspace_id}/pages/{page_id}/files",
          { path, query: { after } },
        );
        files.push(...part.files);
        after = part.next;
      } while (after !== null);
      return files;
    },
    copy: (from, files) =>
      request("POST /api/workspaces/{workspace_id}/pages/{page_id}/files/copy", {
        path,
        body: { from_page_id: from, file_ids: [...files] },
      }),
  };
}
