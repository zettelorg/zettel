import { createTurns } from "@/lib/turns";

import { createUpload, type UploadWatch } from "./client";
import { ApiError, DoneBefore } from "./errors";
import { limits } from "./limits";
import { request } from "./request";
import type { ApiRoutes, FileId, FileList, Import, PageId, StoredFile, WorkspaceId } from "./types";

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

/** A file on a page, in the list of all that are there: there is no other place that tells of it. */
async function fileOnPage(
  path: { workspace_id: WorkspaceId; page_id: PageId },
  file_id: FileId,
): Promise<StoredFile | undefined> {
  let after: FileId | null = null;
  do {
    const part: FileList = await request(
      "GET /api/workspaces/{workspace_id}/pages/{page_id}/files",
      { path, query: { after } },
    );
    const found = part.files.find(({ id }) => id === file_id);
    if (found !== undefined) return found;
    after = part.next;
  } while (after !== null);
  return undefined;
}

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
    // The editor has a block for it already, or makes one.
    query: { name: uploadName(file.name), show: null },
    body: file,
  };
  const send = async () => {
    try {
      return await upload(route, input, on, signal);
    } catch (error) {
      if (!(error instanceof ApiError) || error.code !== "already_done") throw error;
      // The file is there, and only the answer got lost: see `done-before.ts`.
      const made = error.body?.made;
      const stored = made?.kind === "file" ? await fileOnPage(input.path, made.file_id) : null;
      if (stored) return stored;
      throw new DoneBefore(error, "news");
    }
  };
  return inTurn(send, signal);
}

/**
 * Sends an export for the server to read, and tells `on.progress` how many bytes have gone. It answers
 * once all of it is stored, with the import that is then being analysed. It fails as `uploadFile` does.
 * An export does not wait behind the files of pages, and a broken upload cannot be taken up again: it
 * starts anew.
 */
export async function uploadImport(
  workspace: WorkspaceId,
  file: File,
  on: UploadWatch,
  signal: AbortSignal,
): Promise<Import> {
  const route = "POST /api/workspaces/{workspace_id}/imports";
  const path = { workspace_id: workspace };
  try {
    const query = { name: uploadName(file.name) };
    return await upload(route, { path, query, body: file }, on, signal);
  } catch (error) {
    if (!(error instanceof ApiError) || error.code !== "already_done") throw error;
    // The export is there, and only the answer got lost.
    const made = error.body?.made;
    if (made?.kind === "import") {
      const one = { ...path, import_id: made.import_id };
      return await request("GET /api/workspaces/{workspace_id}/imports/{import_id}", { path: one });
    }
    throw new DoneBefore(error, "news");
  }
}
