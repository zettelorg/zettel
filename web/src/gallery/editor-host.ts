import { parseId, timestamp } from "@/api/boundary";
import { ApiError } from "@/api/errors";
import type {
  FileId,
  LinkPreview,
  LinkPreviewContent,
  LinkPreviewState,
  PageId,
  StoredFile,
} from "@/api/types";

import type {
  Asked,
  FileStore,
  LinkShows,
  Offers,
  PageDirectory,
  PageEntry,
  Try,
} from "../editor/ui";
import { createStore } from "../editor/ui/store";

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

/**
 * What a server would know of the links of the page with every state of them: `?page=links`. The
 * word at the end of an address says what became of it, so that each state can be looked at.
 * `?links=off`, `embeds-off` and `down` are a server that shows no previews, one that shows no
 * embeds, and one that does not answer.
 */
const FOUND: LinkPreviewContent = {
  title: "A trip to the coast",
  description:
    "Three days by the sea, with the tide tables, what to bring, and where the ferry leaves.",
  host: "www.example.org",
  picture: null,
  fetched_at: timestamp(new Date("2026-01-05T10:00:00Z")),
};

/** A picture of this page's own making, where a server would have a file. */
const PICTURE = `data:image/svg+xml,${encodeURIComponent(
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 180"><rect width="320" height="180" fill="#8fb8c9"/>' +
    '<path d="M0 120 Q80 95 160 120 T320 120 V180 H0Z" fill="#4f7f96"/><circle cx="250" cy="48" r="22" fill="#f3e2a9"/></svg>',
)}`;

function previewId(n: number) {
  const id = parseId("LinkPreviewId", uuid(n));
  if (id === null) throw new Error("Not the id of a preview");
  return id;
}

const stored = (
  n: number,
  href: string,
  state: LinkPreviewState,
  shown: LinkPreviewContent | null,
): LinkPreview => ({
  id: previewId(n),
  href,
  state,
  shown,
});

const at = (word: string) => `https://example.org/${word}`;

const KNOWN: readonly LinkPreview[] = [
  stored(1, at("trip"), "ready", { ...FOUND, picture: fileId(1) }),
  stored(2, at("plain"), "ready", {
    ...FOUND,
    title: "Notes without a picture",
    description: null,
  }),
  stored(3, at("bare"), "ready", { ...FOUND, title: null, description: null, host: "example.org" }),
  stored(4, at("waiting"), "waiting", null),
  stored(5, at("failed"), "failed", null),
  stored(6, at("stale"), "failed", { ...FOUND, picture: fileId(1) }),
  stored(7, "https://vimeo.com/76979871", "ready", { ...FOUND, picture: fileId(1) }),
];

const here = <Value>(value: Value): Asked<Value> => ({ is: "here", value });

export function demoLinks(mode: string | null): LinkShows {
  const offers = createStore<Asked<Offers>>(
    mode === "down"
      ? { is: "failed" }
      : here({
          link_previews: mode === "off" ? "off" : "on",
          embeds: mode === "embeds-off" ? "off" : "on",
        }),
  );
  const known = new Map(KNOWN.map((preview) => [preview.href, preview]));
  const previews = createStore<Asked<ReadonlyMap<string, LinkPreview>>>(
    mode === "down" ? { is: "failed" } : here(new Map(known)),
  );
  const tries = createStore<ReadonlyMap<string, Try>>(
    new Map<string, Try>([
      [at("asking"), { is: "asking" }],
      [
        at("refused"),
        {
          is: "refused",
          words: "Too many previews were asked for. Try again in a minute.",
          over: known.get(at("refused")) ?? null,
        },
      ],
    ]),
  );
  return {
    offers,
    previews,
    tries,
    again: () => undefined,
    // As a server does: it takes the request, and a moment later it has found something.
    ask: (href) => {
      tries.set(new Map([...tries.get(), [href, { is: "asking" }]]));
      window.setTimeout(() => {
        known.set(href, stored(known.size + 10, href, "ready", { ...FOUND, picture: fileId(1) }));
        previews.set(here(new Map(known)));
        tries.set(new Map([...tries.get()].filter(([link]) => link !== href)));
      }, 900);
    },
    picture: () => PICTURE,
  };
}
