import { useInfiniteQuery, useQueryClient, type InfiniteData } from "@tanstack/react-query";
import { useEffect, useRef } from "react";

import { errorCode } from "@/api/errors";
import { keys } from "@/api/keys";
import { sayRestore, type RestoreTo } from "@/api/place";
import { request } from "@/api/request";
import type {
  PageId,
  ParentRef,
  PublicConsent,
  TrashCursor,
  TrashedPage,
  TrashPart,
  WorkspaceEvent,
} from "@/api/types";
import { useWorkspace } from "@/app/session";
import { refusals } from "@/features/settings";
import { useSureChange } from "@/features/sharing";
import {
  belowPage,
  called,
  sentenceStart,
  useWorkspaceEvents,
  type PublicPlace,
} from "@/features/tree";

export { called };
import { showToast } from "@/ui";

const W = "/api/workspaces/{workspace_id}";

type Parts = InfiniteData<TrashPart, TrashCursor | null>;

/**
 * Whether an announcement can change the trash. A page that goes there disappears for its
 * readers, so `pages_removed` always can. A page that changed matters only if it is in the
 * trash: a rename elsewhere is none of its business. Not `ready` and `resync`: whoever keeps
 * the connection asks for everything of the workspace again then, the trash included.
 */
function changesTrash(event: WorkspaceEvent, loaded: Parts | undefined): boolean {
  if (event.type !== "pages_changed") return WHATEVER_IS_LOADED[event.type];
  const inTrash = new Set(loaded?.pages.flatMap((part) => part.pages.map(({ id }) => id)));
  return event.page_ids.some((id) => inTrash.has(id));
}

/** Every announcement but the one that names pages which changed: that one is asked what is loaded. */
const WHATEVER_IS_LOADED = {
  pages_removed: true,
  tree_changed: true,
  access_changed: true,
  ready: false,
  resync: false,
  spaces_changed: false,
  members_changed: false,
  workspace_changed: false,
  favorites_changed: false,
  tags_changed: false,
  values_changed: false,
  properties_changed: false,
  inbox_changed: false,
} as const satisfies Record<Exclude<WorkspaceEvent["type"], "pages_changed">, boolean>;

/** Nothing comes before the first part of the trash. */
const fromTheTop: TrashCursor | null = null;

/**
 * The pages in the trash that the reader can see, newest first, kept up to date. They come in
 * parts: `data` is every part that was asked for, joined, and `hasNextPage` says that the server
 * has more. How many there are in all it does not say, so nobody here does.
 */
export function useTrash() {
  const { id } = useWorkspace();
  const client = useQueryClient();
  useWorkspaceEvents((event) => {
    const queryKey = keys.trash(id);
    if (changesTrash(event, client.getQueryData<Parts>(queryKey))) {
      void client.invalidateQueries({ queryKey });
    }
  });
  return useInfiniteQuery({
    queryKey: keys.trash(id),
    queryFn: ({ signal, pageParam }) =>
      request(
        `GET ${W}/trash`,
        { path: { workspace_id: id }, query: { after: pageParam } },
        signal,
      ),
    initialPageParam: fromTheTop,
    // The place where a part ends is sent back as it came.
    getNextPageParam: ({ next }) => next,
    select: ({ pages }) => pages.flatMap((part) => part.pages),
    // The screen says each failure itself: a first one, a reload and a next part differ.
    meta: { handles: "all" },
  });
}

const notInTrash = "It is no longer in the trash: somebody has restored it or deleted it for good.";

export const restoreRefusals = refusals(
  ["conflict", notInTrash],
  ["not_found", notInTrash],
  ["page_trashed", "That place is in the trash itself. Choose another one."],
  ["forbidden", "You cannot add pages there. Choose another place."],
);

/** Answers that are a question to the person and not a failure. */
export type RestoreQuestion = "parent_trashed" | "access_would_change" | "would_be_public";

/**
 * What to ask the person after the server asked for more: a place for the page, their consent to
 * who can open it there, or to anybody reading it by a public link. `place` is where it goes.
 */
export type RestoreAsk =
  | { ask: "place" }
  | { ask: "consent"; parent: ParentRef }
  | { ask: "public"; place: PublicPlace };

/** What follows from the server's question about restoring `page` to `to`, or `null` for nothing. */
export function restoreAsk(
  question: RestoreQuestion,
  page: PageId,
  to: RestoreTo,
): RestoreAsk | null {
  switch (question) {
    case "parent_trashed":
      return { ask: "place" };
    case "access_would_change":
      // Only a restore with a place can change who opens the page.
      return to.to === "into" ? { ask: "consent", parent: to.parent } : null;
    case "would_be_public":
      // Its old place may have got a link since it left: the page itself knows where that was.
      if (to.to === "original") return { ask: "public", place: { at: "old_place", of: page } };
      return {
        ask: "public",
        place: belowPage(to.parent.in === "page" ? to.parent.page_id : null),
      };
  }
}

function questionIn(error: unknown): RestoreQuestion | null {
  const code = errorCode(error);
  if (code === "parent_trashed" || code === "access_would_change") return code;
  return code === "would_be_public" ? code : null;
}

export interface Restoring {
  page: TrashedPage;
  to: RestoreTo;
  /** The person's yes to a public link showing the page where it goes. Without it the server asks. */
  public?: PublicConsent;
}

export interface RestoreEvents {
  /** The server wants to know more before it restores: another place, or a consent. */
  onQuestion: (question: RestoreQuestion, asked: Restoring) => void;
  /** The page is out of the trash, and the list was asked for again. */
  onRestored: (page: TrashedPage) => void;
}

const places: Record<RestoreQuestion, string> = {
  parent_trashed: "The page above it is in the trash too, so it needs a new place.",
  access_would_change: "Putting it there changes who can open it, which has to be agreed to.",
  would_be_public: "Anybody could read it there by a public link, which has to be agreed to.",
};

/**
 * Takes a page out of the trash. It leaves the list when the server has restored it and the list
 * was asked for again, not before. Several pages can be on their way at once, so what comes of
 * each is told through `events`, and a failure is said by the name of its page. A question that
 * arrives when the trash is no longer on the screen is said as what it is: not restored, and why.
 */
export function useRestore({ onQuestion, onRestored }: RestoreEvents) {
  const { id } = useWorkspace();
  const here = useRef(true);
  useEffect(() => {
    here.current = true;
    return () => {
      here.current = false;
    };
  }, []);
  return useSureChange({
    send: async (asked: Restoring) => {
      try {
        await request(`POST ${W}/pages/{page_id}/restore`, {
          path: { workspace_id: id, page_id: asked.page.id },
          query: { public: asked.public ?? null },
          body: sayRestore(asked.to),
        });
      } catch (error) {
        const question = questionIn(error);
        if (question !== null && here.current) onQuestion(question, asked);
        if (question !== null && !here.current) {
          const title = `${sentenceStart(called(asked.page))} was not restored. ${places[question]} Open the trash to restore it.`;
          showToast({ title, tone: "danger", timeout: 0 });
        }
        throw error;
      }
    },
    lists: [keys.trash(id)],
    row: ({ page }) => page.id,
    notDone: ({ page }) => `${sentenceStart(called(page))} was not restored.`,
    known: () => restoreRefusals,
    // A question is put to the person, and is no failure to report a second time.
    wanted: ["parent_trashed", "access_would_change", "would_be_public"],
    done: (_nothing, { page }) => {
      showToast({ title: `Restored ${called(page)}`, tone: "success" });
      onRestored(page);
    },
  });
}

export type Restore = ReturnType<typeof useRestore>;

export const deleteRefusals = refusals(["conflict", notInTrash], ["not_found", notInTrash]);

/** Deletes a page in the trash for good, from its dialog. The row goes when the server says so. */
export function useDeleteForGood() {
  const { id } = useWorkspace();
  return useSureChange({
    send: (page: TrashedPage) =>
      request(`DELETE ${W}/pages/{page_id}`, { path: { workspace_id: id, page_id: page.id } }),
    lists: [keys.trash(id)],
    notDone: (page) => `${page.title === "" ? "The page" : called(page)} was not deleted.`,
    known: () => deleteRefusals,
  });
}
