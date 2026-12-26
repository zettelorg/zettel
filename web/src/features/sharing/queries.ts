import { queryOptions, useQuery } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { PageId, SpaceId, WorkspaceId } from "@/api/types";
import { useWorkspace } from "@/app/session";

import type { Directory } from "./grantees";

const W = "/api/workspaces/{workspace_id}";

/**
 * How long an answer counts as new. Pointing at a button asks ahead, and the screen that opens a
 * moment later must not ask the same again. Every change and every announcement from the
 * workspace marks the answers old at once, whatever their age.
 */
const staleTime = 5000;

/** A page without its content: its title, where it is, and what the reader may do with it. */
export const pageQuery = (workspace_id: WorkspaceId, page_id: PageId) =>
  queryOptions({
    queryKey: keys.page(workspace_id, page_id),
    queryFn: ({ signal }) =>
      request(`GET ${W}/pages/{page_id}`, { path: { workspace_id, page_id } }, signal),
    staleTime,
  });

/**
 * For the lists of who has access: an open dialog asks again this often while the window is
 * visible, because somebody else's change is not announced. A failure is the dialog's to say,
 * as "out of date", and not a toast every few seconds.
 */
const whileOpen = { refetchInterval: 5000, meta: { handles: "all" } } as const;

/** Who can open a page, and why. */
export const pageAccessQuery = (workspace_id: WorkspaceId, page_id: PageId) =>
  queryOptions({
    queryKey: keys.access(workspace_id, page_id),
    queryFn: ({ signal }) =>
      request(`GET ${W}/pages/{page_id}/access`, { path: { workspace_id, page_id } }, signal),
    staleTime,
    ...whileOpen,
  });

/** The invites to one page. Only somebody with full access to it may ask. */
export const guestInvitesQuery = (workspace_id: WorkspaceId, page_id: PageId) =>
  queryOptions({
    queryKey: keys.pageInvites(workspace_id, page_id),
    queryFn: ({ signal }) =>
      request(
        `GET ${W}/pages/{page_id}/guest-invites`,
        { path: { workspace_id, page_id } },
        signal,
      ),
    staleTime,
  });

export const membersQuery = (workspace_id: WorkspaceId) =>
  queryOptions({
    queryKey: keys.members(workspace_id),
    queryFn: ({ signal }) => request(`GET ${W}/members`, { path: { workspace_id } }, signal),
    staleTime,
  });

export const groupsQuery = (workspace_id: WorkspaceId) =>
  queryOptions({
    queryKey: keys.groups(workspace_id),
    queryFn: ({ signal }) => request(`GET ${W}/groups`, { path: { workspace_id } }, signal),
    staleTime,
  });

/** Who can open a space. */
export const spaceAccessQuery = (workspace_id: WorkspaceId, space_id: SpaceId) =>
  queryOptions({
    queryKey: keys.spaceAccess(workspace_id, space_id),
    queryFn: ({ signal }) =>
      request(`GET ${W}/spaces/{space_id}/access`, { path: { workspace_id, space_id } }, signal),
    staleTime,
    ...whileOpen,
  });

/**
 * The people and the groups of the workspace, asked for together. Either list may be missing,
 * still on its way or failed: `directory` then leaves it `undefined`, never empty.
 */
export function useDirectory() {
  const { id, name } = useWorkspace();
  const members = useQuery(membersQuery(id));
  const groups = useQuery(groupsQuery(id));
  const directory: Directory = { members: members.data, groups: groups.data, everyone: name };
  return { members, groups, directory };
}

export type DirectoryState = ReturnType<typeof useDirectory>;
