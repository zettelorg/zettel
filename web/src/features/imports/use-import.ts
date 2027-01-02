import { useInfiniteQuery, useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useSearch } from "@tanstack/react-router";
import { useCallback, useEffect, useSyncExternalStore } from "react";

import { keys } from "@/api/keys";
import { joined, nextPart } from "@/api/list";
import { request } from "@/api/request";
import type {
  Import,
  ImportId,
  ImportItemFilter,
  ImportWarning,
  ItemOrdinal,
  PublicConsent,
  StartImport,
} from "@/api/types";
import { useMe, useWorkspace } from "@/app/session";
import { refusals, useChange } from "@/features/changes";

import { forgetChoices } from "./choices";
import { importQuery, importsQuery, isGone, isOpen, POLL_MS } from "./queries";
import { importUpload, type UploadState } from "./upload-store";

const W = "/api/workspaces/{workspace_id}";

/**
 * The upload of this tab, as far as it concerns the workspace that is open. Whoever calls this
 * shows it: the store is told that the screen of this workspace is open.
 */
export function useUpload(): UploadState {
  const { id } = useWorkspace();
  const state = useSyncExternalStore(importUpload.subscribe, importUpload.get);
  useEffect(() => importUpload.watch(id), [id]);
  return state.is !== "idle" && state.workspace !== id ? { is: "idle" } : state;
}

/** Whether this tab is sending an export to another workspace: it sends one at a time. */
export function useBusyElsewhere(): boolean {
  const { id } = useWorkspace();
  const state = useSyncExternalStore(importUpload.subscribe, importUpload.get);
  return state.is === "sending" && state.workspace !== id;
}

/** Shows another import on the screen, or the start when there is none to show. */
export function useShow(): (id: ImportId | null) => void {
  const navigate = useNavigate();
  const { slug } = useWorkspace();
  return useCallback(
    (id) =>
      void navigate({
        to: "/w/$slug/settings/import",
        params: { slug },
        search: id === null ? {} : { import: id },
        replace: true,
      }),
    [navigate, slug],
  );
}

/** The imports that there have been, newest first: those that were asked for so far. */
export interface Earlier {
  imports: readonly Import[];
  /** The server has more. */
  hasMore: boolean;
  asking: boolean;
  /** Why the next part did not come. */
  failure: Error | null;
  more: () => Promise<{ isError: boolean }>;
}

/** Which import the screen is about, as far as the list of them says. */
export type Choice =
  | { is: "loading" }
  /** Nothing is known: the list could not be loaded. */
  | { is: "unknown"; error: Error; retry: () => void; retrying: boolean }
  /** No import to show: the place to begin one. */
  | { is: "start"; earlier: Earlier }
  /** This one. `listed` is what the list said of it, if it has it. */
  | { is: "import"; id: ImportId; listed: Import | undefined };

/**
 * Which import the screen shows: the one its address names, or else the reader's own that is not
 * over, since that is the one that waits for them. An upload that this tab has finished is taken
 * over from where it was kept, and shown.
 */
export function useChoice(): Choice {
  const workspace = useWorkspace();
  const me = useMe().user_id;
  const client = useQueryClient();
  const show = useShow();
  const { import: selected } = useSearch({ strict: false });
  const upload = useUpload();
  // An upload of this tab that ended without an answer may have reached the server all the same:
  // the last byte had gone, or the server refuses because it has one already. The list says which.
  const ended = upload.is === "ended";
  /** The reader's own import that is not over, unless it is what is left of that upload. */
  const waits = ({ by, status }: Import): boolean =>
    by?.user_id === me && isOpen(status) && !(ended && status.is === "uploading");
  const list = useInfiniteQuery({
    ...importsQuery(workspace.id),
    // What this tab stopped sending is still listed as arriving, until the server has noticed.
    // The list is asked again until it says what became of it.
    refetchInterval: ({ state }) =>
      ended &&
      state.data !== undefined &&
      joined(state.data).some(({ by, status }) => by?.user_id === me && status.is === "uploading")
        ? POLL_MS
        : false,
  });

  const stored = upload.is === "stored" ? upload.stored : null;
  useEffect(() => {
    if (stored === null) return;
    client.setQueryData(keys.import(workspace.id, stored.id), stored);
    void client.invalidateQueries({ queryKey: keys.imports(workspace.id), exact: true });
    importUpload.clear(workspace.id);
    show(stored.id);
  }, [stored, client, workspace.id, show]);

  useEffect(() => {
    if (ended) void client.invalidateQueries({ queryKey: keys.imports(workspace.id), exact: true });
  }, [ended, client, workspace.id]);

  // Nothing is left to choose for the imports that are over, wherever they ended.
  // As one text, which is the same for the same imports: the list is new with every answer.
  const over = list.data
    ?.filter(({ status }) => !isOpen(status))
    .map(({ id }) => id)
    .join(" ");
  useEffect(() => {
    if (over !== undefined) forgetChoices(over.split(" "));
  }, [over]);

  const waiting = list.data?.find(waits);
  // The address names it from now on: it stays on the screen when it is over, as a result.
  const found = selected === undefined ? waiting?.id : undefined;
  useEffect(() => {
    if (found === undefined) return;
    // The server has it, so what the upload to this workspace said of its own end is not so.
    importUpload.clear(workspace.id);
    show(found);
  }, [found, show, workspace.id]);
  const id = selected ?? stored?.id ?? waiting?.id;
  if (id !== undefined) {
    return { is: "import", id, listed: list.data?.find((entry) => entry.id === id) };
  }
  if (list.data !== undefined) {
    const earlier = {
      imports: list.data,
      hasMore: list.hasNextPage,
      asking: list.isFetchingNextPage,
      failure: list.isFetchNextPageError ? list.error : null,
      more: list.fetchNextPage,
    };
    return { is: "start", earlier };
  }
  if (list.error === null) return { is: "loading" };
  const retry = () => void list.refetch();
  return { is: "unknown", error: list.error, retry, retrying: list.isRefetching };
}

/** What is known of one import. */
export type Known =
  | { is: "loading" }
  /** The server says that it is not there, or not the reader's to see. */
  | { is: "missing" }
  /** The server could not be asked, and nothing is known of it yet. It is asked again by itself. */
  | { is: "unknown"; error: Error; retry: () => void; retrying: boolean }
  /** `stale`: the server could not be asked the last time, so this may be out of date. */
  | { is: "known"; shown: Import; stale: boolean };

/**
 * One import, asked for again every two seconds while it moves by itself, and after a question
 * that failed.
 */
export function useImport(id: ImportId, listed: Import | undefined): Known {
  const workspace = useWorkspace();
  const client = useQueryClient();
  const one = useQuery({
    ...importQuery(workspace.id, id),
    // What the list said of it, until its own answer is there.
    placeholderData: () => listed,
  });
  // The list says the same of it as its own answer, so that an import that is over is not taken
  // for one that still waits.
  const answer = one.isPlaceholderData ? undefined : one.data;
  useEffect(() => {
    if (answer === undefined) return;
    client.setQueryData(importsQuery(workspace.id).queryKey, (list) =>
      list === undefined
        ? undefined
        : {
            ...list,
            pages: list.pages.map((part) => ({
              ...part,
              items: part.items.map((entry) => (entry.id === answer.id ? answer : entry)),
            })),
          },
    );
    // What was chosen for it is of no use once it is over.
    if (!isOpen(answer.status)) forgetChoices([answer.id]);
  }, [answer, client, workspace.id]);
  const gone = one.error !== null && isGone(one.error);
  useEffect(() => {
    // Nor once the server does not have it.
    if (gone) forgetChoices([id]);
  }, [gone, id]);
  // Gone is gone, also for one that was on the screen a moment ago. Any other failure says
  // nothing about the import: a server that is away for a moment has not removed it.
  if (gone) return { is: "missing" };
  if (one.data !== undefined) return { is: "known", shown: one.data, stale: one.isError };
  if (one.error === null) return { is: "loading" };
  const retry = () => void one.refetch();
  return { is: "unknown", error: one.error, retry, retrying: one.isRefetching };
}

const startRefusals = refusals(
  [
    "import_running",
    "Another import is running in this workspace, and one runs at a time. Yours stays ready: start it when the other one is done.",
  ],
  // The import itself is still there: the screen has asked, and would show that it is not.
  ["not_found", "That place is not there any more. Choose another one."],
  ["not_your_import", "Only whoever uploaded this export can start it."],
  ["forbidden", "You may not add pages in that place. Choose another one."],
  ["page_trashed", "That place is in the trash. Choose another one."],
);

/** What starts an import: where it goes and what comes along, and what the person agreed to. */
export interface Starting {
  body: StartImport;
  /** Their yes to a public link showing the new pages in that place. Without it the server asks. */
  public: PublicConsent;
}

/**
 * Starts an import that is ready. The screen then shows it running. Where a public link shows
 * the place, the server asks first and starts nothing.
 */
export function useStart(shown: Import) {
  const workspace = useWorkspace();
  const client = useQueryClient();
  const queryKey = keys.import(workspace.id, shown.id);
  return useChange<Starting, Import>({
    send: ({ body, public: consent }) =>
      request(`POST ${W}/imports/{import_id}/start`, {
        path: { workspace_id: workspace.id, import_id: shown.id },
        query: { public: consent },
        body,
      }),
    // A question that is put to the person, and no failure to report.
    wanted: ["would_be_public"],
    notDone: () => "The import was not started.",
    known: () => startRefusals,
    unknown: () => "We don't know if the import was started.",
    done: (started) => {
      forgetChoices([shown.id]);
      client.setQueryData(queryKey, started);
    },
    // A refusal often means that it is not ready any more: the screen shows what it is now.
    settled: (_answer, error) =>
      error === null ? undefined : client.invalidateQueries({ queryKey }),
  });
}

/**
 * Discards an import that has not started, or stops one that runs. One that is gone already is
 * what was wanted, and no failure: somebody else was quicker.
 */
export function useCancel(notDone: string, unknown: string) {
  const workspace = useWorkspace();
  const client = useQueryClient();
  return useChange<Import, null>({
    send: async ({ id }) => {
      const path = { workspace_id: workspace.id, import_id: id };
      try {
        return await request(`DELETE ${W}/imports/{import_id}`, { path });
      } catch (error) {
        if (!isGone(error)) throw error;
        return null;
      }
    },
    row: ({ id }) => id,
    notDone: () => notDone,
    unknown: () => unknown,
    done: (_nothing, { id }) => forgetChoices([id]),
    settled: () => client.invalidateQueries({ queryKey: keys.imports(workspace.id) }),
  });
}

/** Deletes what the server keeps of the export of an import that is over. */
export function useDropRecord() {
  const workspace = useWorkspace();
  const client = useQueryClient();
  return useChange<Import, null>({
    send: ({ id }) =>
      request(`DELETE ${W}/imports/{import_id}/record`, {
        path: { workspace_id: workspace.id, import_id: id },
      }),
    row: ({ id }) => id,
    notDone: () => "Nothing was deleted.",
    unknown: () => "We don't know if it was deleted.",
    settled: () => client.invalidateQueries({ queryKey: keys.imports(workspace.id) }),
  });
}

/** Nothing comes before the first item. */
const fromTheTop: ItemOrdinal | null = null;

/** Which notes of an import: those in one state, or those that a line of the report is about. */
export type WhichItems = { state: ImportItemFilter } | { warning: ImportWarning };

/** Some notes of an import, five hundred at a time, in the order of the export. */
export function useItems(id: ImportId, which: WhichItems) {
  const state = "state" in which ? which.state : null;
  const warning = "warning" in which ? which.warning : null;
  const workspace = useWorkspace();
  return useInfiniteQuery({
    queryKey: [...keys.importItems(workspace.id, id), which],
    queryFn: ({ signal, pageParam }) =>
      request(
        `GET ${W}/imports/{import_id}/items`,
        {
          path: { workspace_id: workspace.id, import_id: id },
          query: { state, warning, after: pageParam },
        },
        signal,
      ),
    initialPageParam: fromTheTop,
    getNextPageParam: nextPart,
    // The list says in its own place that it could not be loaded.
    meta: { handles: "all" },
  });
}
