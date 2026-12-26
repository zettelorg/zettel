import { createTurns } from "@/lib/turns";

import { createUpload, type UploadWatch } from "./client";
import { fileOnPage } from "./done-before";
import { ApiError, DoneBefore } from "./errors";
import { limits } from "./limits";
import { request } from "./request";
import type { ApiRoutes, PageId, StoredFile, WorkspaceId } from "./types";

/** The routes that take the bytes of a file. `request` is not made for them. */
type FileRoutes = {
  [
    Route in keyof ApiRoutes as ApiRoutes[Route]["body"] extends Blob ? Route : never
  ]: ApiRoutes[Route];
};

const upload = createUpload<FileRoutes>();

/** As many as the server takes from one person at a time. It refuses those that wait there for long. */
const inTurn = createTurns(3);

export type { UploadWatch };

/** The name as the server takes it: no longer than a file name may be, cut between characters. */
export const uploadName = (name: string): string =>
  Array.from(name).slice(0, limits.file_name_chars).join("");

/**
 * Stores a file on a page, after those that came before it, and tells `on.progress` how many bytes have gone. It throws an `ApiError`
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
  const route = "POST /api/workspaces/{workspace_id}/pages/{page_id}/files";
  const input = {
    path: { workspace_id: workspace, page_id: page },
    query: { name: uploadName(file.name) },
    body: file,
  };
  const send = async () => {
    try {
      return await upload(route, input, on, signal);
    } catch (error) {
      if (!(error instanceof ApiError) || error.code !== "already_done") throw error;
      // The file is there, and only the answer got lost: see `done-before.ts`.
      const made = error.body?.made;
      const stored =
        made?.kind === "file" ? await fileOnPage(request, input.path, made.file_id) : null;
      if (stored) return stored;
      throw new DoneBefore(error, "news");
    }
  };
  return inTurn(send, signal);
}
