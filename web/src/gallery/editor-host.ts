import { parseId } from "@/api/boundary";
import { ApiError } from "@/api/errors";
import type { FileId, PageId, StoredFile } from "@/api/types";

import type { FileStore, PageDirectory, PageEntry } from "../editor/ui";

/** An id that looks like the server's, made from a number. */
const uuid = (n: number): string => `${String(n).padStart(8, "0")}-0000-4000-8000-000000000000`;

function pageId(n: number): PageId {
  const id = parseId("PageId", uuid(n));
  if (id === null) throw new Error("Not a page id");
  return id;
}

function fileId(n: number): FileId {
  const id = parseId("FileId", uuid(n));
  if (id === null) throw new Error("Not a file id");
  return id;
}

/** The page this document pretends to be. */
export const DEMO_PAGE = pageId(1);

const TITLES: readonly [string, string, string | null][] = [
  ["Close codes", "Engineering / Architecture", null],
  ["Save acknowledgements", "Engineering / Architecture", "✅"],
  ["Search ranking", "Engineering", null],
  ["Weekly notes", "Private", "🗒️"],
  ["", "Private", null],
];

/** A workspace of a few pages, kept in this tab. A sub-page gets its title a moment after it is made. */
export function demoPages(): PageDirectory {
  const entries = new Map<PageId, PageEntry>(
    TITLES.map(([title, place, icon], index) => {
      const id = pageId(index + 10);
      return [id, { id, title, place, icon }];
    }),
  );
  const listeners = new Set<() => void>();
  return {
    find: (id) => entries.get(id) ?? null,
    subscribe: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    search: (query) =>
      [...entries.values()].filter(({ title }) =>
        title.toLowerCase().includes(query.toLowerCase()),
      ),
    href: (id) => `#page-${id}`,
    open: (id) => {
      window.location.hash = `page-${id}`;
    },
    createSubpage: () => {
      const id = pageId(entries.size + 10);
      window.setTimeout(() => {
        entries.set(id, { id, title: "", place: "Blocks", icon: null });
        for (const listener of listeners) listener();
      }, 150);
      return Promise.resolve(id);
    },
  };
}

const wait = (ms: number) => new Promise((resolve) => window.setTimeout(resolve, ms));

/**
 * The files of this document, kept in this tab: a file that is "uploaded" becomes an address of the
 * browser's own. `failures` uploads fail first, to see what a failed one looks like.
 */
export function demoFiles(failures: number): FileStore {
  const files = new Map<FileId, { stored: StoredFile; url: string }>();
  let failed = 0;
  let isRefusing = false;
  // A browser test asks for this: every upload is refused from then on, as too large a file is.
  Object.assign(window, { zettelFiles: { refuse: () => (isRefusing = true) } });
  return {
    page: DEMO_PAGE,
    url: (id) => files.get(id)?.url ?? `/missing-file-${id}`,
    list: () => Promise.resolve([...files.values()].map(({ stored }) => stored)),
    copy: () => Promise.resolve([]),
    upload: async (file, on, signal) => {
      for (let step = 1; step <= 4; step++) {
        await wait(120);
        if (signal.aborted) throw new DOMException("The upload was stopped", "AbortError");
        on.progress((file.size * step) / 4);
      }
      if (isRefusing) {
        const body = {
          code: "payload_too_large",
          message: "The file is too large",
          field: null,
          made: null,
        } as const;
        throw new ApiError(413, "The file is too large", body);
      }
      if (failed < failures) {
        failed += 1;
        throw new Error("The connection broke");
      }
      const id = fileId(files.size + 100);
      const kind = file.type.startsWith("image/") ? "image" : "document";
      const stored: StoredFile = { id, name: file.name, kind, size_bytes: file.size };
      files.set(id, { stored, url: URL.createObjectURL(file) });
      return stored;
    },
  };
}
