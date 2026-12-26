import { parseId } from "@/api/boundary";
import { ApiError } from "@/api/errors";
import type { FileId, StoredFile } from "@/api/types";

import { createStore, type Store } from "../store";
import type { FileStore } from "./store";

/** The id in a block's attribute, if it is one. A document may hold anything there. */
export const fileIdOf = (stored: unknown): FileId | null =>
  typeof stored === "string" ? parseId("FileId", stored) : null;

/** Whether blocks of that name hold a file. */
export const holdsFile = (name: string): boolean => name === "image" || name === "file";

/** The files of a page as far as they are known, and how the last asking for them ended. */
export interface Known {
  files: ReadonlyMap<FileId, StoredFile>;
  /** `refused`: the server answered that this reader gets no list, or that the page is gone. */
  asked: "never" | "answered" | "failed" | "refused";
  /** Whether the list is being asked for at this moment. */
  isAsking: boolean;
}

/**
 * What the blocks and a paste know of the files of one page. A file that the list lacks may have
 * been added by somebody else since, so the list is asked for once more before it counts as missing.
 */
export interface KnownFiles {
  state: Store<Known>;
  /** Files that the list did not have, and that it was asked for once more. */
  sought: Set<FileId>;
  /** When a list that did not come may be asked for again without anybody asking. */
  askAgainAt: number;
}

export const createKnown = (): KnownFiles => ({
  state: createStore<Known>({ files: new Map(), asked: "never", isAsking: false }),
  sought: new Set(),
  askAgainAt: 0,
});

/** After a list that did not come, the server is left alone for this long. */
const PATIENCE = 10_000;

/** An answer that will be the same next time: nothing of this page is for this reader. */
const isRefusal = (error: unknown): boolean =>
  error instanceof ApiError && (error.status === 403 || error.status === 404);

/**
 * Makes sure the page's files are known, this one among them. `pressed`: somebody asked for it by
 * hand, which neither waits nor counts as the second asking.
 */
export function seek(known: KnownFiles, store: FileStore, id: FileId, pressed = false): void {
  const before = known.state.get();
  if (before.isAsking || before.files.has(id)) return;
  if (!pressed && (Date.now() < known.askAgainAt || known.sought.has(id))) return;
  if (before.asked === "answered") known.sought.add(id);
  known.state.set({ ...before, isAsking: true });
  store.list().then(
    (list) => {
      // What arrived while the list was on its way is on the page as well.
      const files = new Map(known.state.get().files);
      for (const file of list) files.set(file.id, file);
      known.askAgainAt = 0;
      known.state.set({ files, asked: "answered", isAsking: false });
    },
    (error: unknown) => {
      known.askAgainAt = Date.now() + PATIENCE;
      const asked = isRefusal(error) ? "refused" : "failed";
      known.state.set({ files: known.state.get().files, asked, isAsking: false });
    },
  );
}

/**
 * What is known of one file. `unchecked`: the server could not be asked, which is not a no; a server
 * that refuses to say has said no. `unknown`: nobody has said yet, and until then the file counts as
 * there.
 */
export type Standing = "here" | "unknown" | "unchecked" | "missing";

export function standingOf(known: KnownFiles, { files, asked }: Known, id: FileId): Standing {
  if (files.has(id)) return "here";
  if (asked === "failed") return "unchecked";
  if (asked === "refused") return "missing";
  return asked === "answered" && known.sought.has(id) ? "missing" : "unknown";
}

/** Files that have just arrived are on the page, whatever the list said before. */
export function nowKnown(known: KnownFiles, arrived: readonly StoredFile[]): void {
  const before = known.state.get();
  const files = new Map(before.files);
  for (const file of arrived) files.set(file.id, file);
  known.state.set({ ...before, files });
}
