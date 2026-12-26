import { createUpload, type UploadWatch } from "./client";
import { limits } from "./limits";
import type { ApiRoutes, PageId, StoredFile, WorkspaceId } from "./types";

/** The routes that take the bytes of a file. `request` is not made for them. */
type FileRoutes = {
  [
    Route in keyof ApiRoutes as ApiRoutes[Route]["body"] extends Blob ? Route : never
  ]: ApiRoutes[Route];
};

const upload = createUpload<FileRoutes>();

export type { UploadWatch };

/** The name as the server takes it: no longer than a file name may be, cut between characters. */
export const uploadName = (name: string): string =>
  Array.from(name).slice(0, limits.file_name_chars).join("");

/**
 * Stores a file on a page, and tells `on.progress` how many bytes have gone. It throws an `ApiError`
 * for an answer that is not 2xx, an `AbortError` when `signal` stops it, and a `TypeError` when the
 * connection breaks.
 */
export function uploadFile(
  workspace: WorkspaceId,
  page: PageId,
  file: File,
  on: UploadWatch,
  signal: AbortSignal,
): Promise<StoredFile> {
  return upload(
    "POST /api/workspaces/{workspace_id}/pages/{page_id}/files",
    {
      path: { workspace_id: workspace, page_id: page },
      query: { name: uploadName(file.name) },
      body: file,
    },
    on,
    signal,
  );
}
