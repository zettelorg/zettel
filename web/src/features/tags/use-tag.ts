import { useInfiniteQuery, useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { BlockColor, PageId, Tag, TagId } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { refusals, showAtOnce, useChange } from "@/features/changes";
import { showToast } from "@/ui";

import { tagsQuery } from "./queries";

const W = "/api/workspaces/{workspace_id}";

/** What is known of a tag by its id: not yet, that it is not among the reader's, or the tag. */
export type TagState =
  | { status: "loading" }
  | { status: "missing" }
  | { status: "known"; tag: Tag };

/** One tag of the workspace, from the list of all that the reader knows. */
export function useTag(id: TagId): TagState {
  const workspace = useWorkspace();
  const tags = useQuery(tagsQuery(workspace.id));
  if (tags.data === undefined) {
    // The screen that stands in for one that could not be loaded says it, and tries again.
    if (tags.error !== null) throw tags.error;
    return { status: "loading" };
  }
  const tag = tags.data.find((one) => one.id === id);
  return tag === undefined ? { status: "missing" } : { status: "known", tag };
}

/** Nothing comes before the first part of a list of pages. */
const fromTheTop: PageId | null = null;

/** The pages with a tag that the reader can open, a hundred at a time. */
export function useTaggedPages(tag_id: TagId) {
  const { id: workspace_id } = useWorkspace();
  return useInfiniteQuery({
    queryKey: keys.taggedPages(workspace_id, tag_id),
    queryFn: ({ signal, pageParam }) =>
      request(
        `GET ${W}/tags/{tag_id}/pages`,
        { path: { workspace_id, tag_id }, query: { after: pageParam } },
        signal,
      ),
    initialPageParam: fromTheTop,
    getNextPageParam: ({ next }) => next,
    staleTime: 5000,
    // The screen says in its own place that the pages could not be loaded.
    meta: { handles: "all" },
  });
}

/**
 * How many pages have a tag, as far as the reader can tell: those they can open, and of those
 * only the parts that were asked for so far.
 */
export function pagesWith(loaded: number, hasMore: boolean): string {
  const pages = loaded === 1 ? "1 page" : `${loaded} pages`;
  return hasMore ? `more than ${pages}` : pages;
}

const gone = ["not_found", "This tag does not exist any more."] as const;

const renameRefusals = refusals(gone, [
  "conflict",
  "There is a tag with this name already. Two tags may not differ in capital letters only.",
]);

/** Gives a tag another name, on every page that has it. */
export function useRename(tag: Tag) {
  const workspace = useWorkspace();
  const client = useQueryClient();
  const change = useChange<string, Tag>({
    send: (name) =>
      request(`PATCH ${W}/tags/{tag_id}`, {
        path: { workspace_id: workspace.id, tag_id: tag.id },
        body: { edit: "rename", name },
      }),
    notDone: () => `“${tag.name}” was not renamed.`,
    unknown: () => `We don't know if “${tag.name}” was renamed.`,
    known: () => renameRefusals,
    settled: () => client.invalidateQueries({ queryKey: keys.tags(workspace.id) }),
  });
  return { ...change, refusals: renameRefusals };
}

/**
 * Gives a tag another colour. It is shown at once, and taken back with a sentence when the
 * server refuses.
 */
export function useRecolor(tag: Tag) {
  const workspace = useWorkspace();
  const client = useQueryClient();
  const queryKey = keys.tags(workspace.id);
  const paint = (color: BlockColor) => (now: Tag[]) =>
    now.map((one) => (one.id === tag.id ? { ...one, color } : one));
  return useChange<BlockColor, Tag>({
    scope: `colour-of-${tag.id}`,
    row: () => tag.id,
    send: (color) =>
      request(`PATCH ${W}/tags/{tag_id}`, {
        path: { workspace_id: workspace.id, tag_id: tag.id },
        body: { edit: "set_color", color },
      }),
    notDone: () => `The colour of “${tag.name}” was not changed.`,
    unknown: () => `We don't know if the colour of “${tag.name}” was changed.`,
    known: () => refusals(gone),
    // An answer that is on its way is not waited for: the list itself stays as it is.
    early: (color) => showAtOnce<Tag[]>(client, queryKey, paint(color), paint(tag.color)),
    settled: () => client.invalidateQueries({ queryKey }),
  });
}

/** Deletes a tag, off every page, and leaves its screen for the home of the workspace. */
export function useDelete(tag: Tag) {
  const workspace = useWorkspace();
  const client = useQueryClient();
  const navigate = useNavigate();
  return useChange<Tag, null>({
    send: ({ id }) =>
      request(`DELETE ${W}/tags/{tag_id}`, { path: { workspace_id: workspace.id, tag_id: id } }),
    notDone: () => `“${tag.name}” was not deleted.`,
    unknown: () => `We don't know if “${tag.name}” was deleted.`,
    done: async () => {
      showToast({ title: `The tag “${tag.name}” was deleted.`, tone: "success" });
      await navigate({ to: "/w/$slug", params: { slug: workspace.slug } });
    },
    settled: () => client.invalidateQueries({ queryKey: keys.tags(workspace.id) }),
  });
}
