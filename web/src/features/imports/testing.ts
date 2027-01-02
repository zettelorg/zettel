import { vi } from "vitest";

import type {
  Import,
  ImportFile,
  ImportItem,
  ImportItems,
  ImportLeft,
  ImportOutcome,
  ImportReport,
  ImportStatus,
  ImportedNote,
  Me,
  Space,
  WorkspaceRole,
} from "@/api/types";
import type { UploadWatch } from "@/api/upload";
import { uploadImport } from "@/api/upload";
import { apiFailure, type MockHandlers } from "@/test/api-mock";
import { testId, testTime } from "@/test/ids";
import { listOf } from "@/test/lists";
import { aNode } from "@/test/pages";
import { aWorkspace } from "@/test/people";
import { whenTestEnds } from "@/test/rest";
import { engineering, mine, openApp, W } from "@/test/workspace";

import { importUpload } from "./upload-store";

export const path = "/w/family/settings/import";
export const ana = testId("UserId", 1);
const ben = testId("UserId", 2);

/** The page that an import puts everything under. */
export const root = aNode(40, { title: "Imported from Trilium" });

export const report: ImportReport = {
  source: "trilium",
  notes_in_export: 4300,
  importable: 4212,
  skipped: 88,
  skipped_by: [
    { reason: "protected", notes: 8 },
    { reason: "script", notes: 80 },
  ],
  clones: 7,
  files: 1203,
  unlinked_attachments: 5,
  copied_attachments: 0,
  unresolved_links: 14,
  kept_attributes: 0,
  record_mib: 9,
  by_type: [
    { note_type: "text", importable: 4100, skipped: 2 },
    { note_type: "code", importable: 112, skipped: 60 },
    { note_type: "render", importable: 0, skipped: 20 },
    { note_type: "geoMap", importable: 0, skipped: 6 },
  ],
  labels: {
    is: "shown",
    tags: [
      { name: "project", pages: 12 },
      { name: "todo", pages: 30 },
      { name: "recipe", pages: 1 },
    ],
  },
  warnings: [
    { warning: "formatting_lost", count: 312, notes: 41 },
    { warning: "damaged_content", count: 2, notes: 2 },
    { warning: "custom_task_state", count: 40, notes: 1 },
  ],
};

/** The file of an import, as whoever uploaded it sees it. */
export const named = (name: string): ImportFile => ({ is: "shown", name });

/** An import of Ana's in a state, the fourth of the workspace unless a test says otherwise. */
export function anImport(status: ImportStatus, changes: Partial<Import> = {}): Import {
  return {
    id: testId("ImportId", 4),
    file: named("notes.zip"),
    created_at: testTime("2026-12-26T10:00:00Z"),
    by: { user_id: ana, display_name: "Ana" },
    status,
    ...changes,
  };
}

export const bens = (status: ImportStatus, n = 9): Import =>
  anImport(status, {
    id: testId("ImportId", n),
    file: { is: "private" },
    by: { user_id: ben, display_name: "Ben" },
  });

/** One that waits for its owner, with what differs from the report above. */
export const readyWith = (
  changes: Partial<ImportReport> = {},
  more: Partial<Omit<Extract<ImportStatus, { is: "ready" }>, "is" | "report">> = {},
): Import =>
  anImport({
    is: "ready",
    report: { ...report, ...changes },
    existing: 0,
    room: { files_mib: 300, unlinked_files_mib: 20, free_mib: 9000 },
    // Far enough ahead that the upload is still kept whenever the tests run.
    dropped_at: testTime("2099-01-02T10:00:00Z"),
    ...more,
  });

export const ready = readyWith();
export const analysing = anImport({ is: "analysing" });
export const running = (done: number): Import =>
  anImport({ is: "running", root_page_id: root.id, done, total: 4212 });
/** An import that is through, with these numbers for what became of the notes. */
export const withOutcome = (
  counts: Omit<ImportOutcome, "warnings">,
  record_mib = report.record_mib,
): Import =>
  anImport({
    is: "done",
    root_page_id: root.id,
    report: { ...report, record_mib },
    outcome: { ...counts, warnings: report.warnings },
    at: testTime("2026-12-26T10:20:00Z"),
  });
const counts = { imported: 4200, existing: 10, skipped: 88, failed: 2 };
export const done = withOutcome(counts);
/** The same when so much is kept of the export. */
export const withRecord = (mib: number): Import => withOutcome(counts, mib);

/** What an import has left behind under its page. */
export const leftPages = (made: number, record_mib = report.record_mib): ImportLeft => ({
  is: "pages",
  root_page_id: root.id,
  made,
  record_mib,
});

export const titled = (title: string): ImportedNote => ({
  is: "shown",
  title,
  above: null,
  details: [],
});

export const skipped = (n: number, changes: Partial<ImportItem> = {}): ImportItem => ({
  ordinal: n,
  note: titled(`Script ${n}`),
  warnings: [],
  note_type: "code",
  state: { is: "skipped", reason: "script" },
  ...changes,
});

/** A server that has these imports, newest first, and gives out their items in parts. */
export function importServer(imports: readonly Import[] = [], items: readonly ImportItem[] = []) {
  const all = new Map(imports.map((one) => [one.id, one]));
  const handlers: MockHandlers = {
    [`GET ${W}/imports`]: () => listOf([...all.values()]),
    [`GET ${W}/imports/{import_id}`]: ({ path: { import_id } }) =>
      all.get(import_id) ?? apiFailure("not_found"),
    [`GET ${W}/imports/{import_id}/items`]: ({ query }): ImportItems => {
      const after = query["after"] === undefined ? -1 : Number(query["after"]);
      const rest = items.filter(
        ({ ordinal, state, warnings }) =>
          ordinal > after &&
          (query["state"] === undefined || state.is === query["state"]) &&
          (query["warning"] === undefined ||
            warnings.some(({ warning }) => warning === query["warning"])),
      );
      const part = rest.slice(0, 2);
      return {
        items: part,
        next: rest.length > part.length ? (part.at(-1)?.ordinal ?? null) : null,
      };
    },
  };
  return {
    handlers,
    /** The server's state of an import changes, as it does while it works. */
    put: (one: Import) => all.set(one.id, one),
    drop: (one: Import) => all.delete(one.id),
  };
}

export interface Opening {
  imports?: readonly Import[];
  /** The spaces that the reader can open, when those are not the usual two. */
  spaces?: readonly Space[];
  items?: readonly ImportItem[];
  role?: WorkspaceRole;
  at?: string;
  me?: Partial<Me>;
  more?: MockHandlers;
}

/** Opens the import screen of Family as Ana, on a server with these imports. */
export async function openImport({
  imports,
  items,
  spaces = [engineering, mine],
  role = "member",
  at,
  more,
}: Opening = {}) {
  const server = importServer(imports, items);
  // What an upload left in this tab is not the next test's.
  whenTestEnds(() => importUpload.clear("any"));
  const app = await openApp({
    pages: [root],
    spaces: [...spaces],
    at: at ?? path,
    me: { workspaces: [aWorkspace({ role })] },
    more: { ...server.handlers, ...more },
  });
  return { ...app, server };
}

/** The network under an upload, played by the test. `vi.mock("@/api/upload")` comes first. */
export function uploadNetwork() {
  const sent: { file: File; watch: UploadWatch; signal: AbortSignal }[] = [];
  let settle: { resolve: (stored: Import) => void; reject: (error: unknown) => void } | null = null;
  vi.mocked(uploadImport).mockImplementation(
    (_workspace, file, watch, signal) =>
      new Promise<Import>((resolve, reject) => {
        sent.push({ file, watch, signal });
        settle = { resolve, reject };
        signal.addEventListener("abort", () => reject(new DOMException("stopped", "AbortError")));
      }),
  );
  return {
    sent,
    progress: (bytes: number) => sent.at(-1)?.watch.progress(bytes),
    answer: (stored: Import) => settle?.resolve(stored),
    fail: (error: unknown) => settle?.reject(error),
  };
}

/** A ZIP of so many bytes. */
export const aZip = (size = 2_000_000, name = "notes.zip") => {
  const content = new Uint8Array(size);
  content.set([0x50, 0x4b, 0x03, 0x04]);
  return new File([content], name, { type: "application/zip" });
};
