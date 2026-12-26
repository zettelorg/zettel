import type { CopiedFile, FileDisposition, FileId, PageId, StoredFile } from "@/api/types";

/**
 * The files of the page that is open, as the blocks need them. A page on a server gets `pageFiles`;
 * a document without one has no files, and offers none.
 */
export interface FileStore {
  /** The page the files belong to: a file is on one page only. */
  readonly page: PageId;
  /** Where the browser loads a file of this page from. */
  url: (file: FileId, disposition: FileDisposition) => string;
  /** Stores a file on this page. `progress` is told how many bytes have gone so far. */
  upload: (
    file: File,
    on: { progress: (sent: number) => void },
    signal: AbortSignal,
  ) => Promise<StoredFile>;
  /** Every file of this page. */
  list: () => Promise<readonly StoredFile[]>;
  /** Puts files of another page on this one as well, and says what each is here. */
  copy: (from: PageId, files: readonly FileId[]) => Promise<readonly CopiedFile[]>;
}
