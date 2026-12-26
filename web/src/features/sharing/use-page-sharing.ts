import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type {
  InviteId,
  NewGuestInvite,
  PageId,
  RestrictKeep,
  SetGrant,
  WorkspaceId,
} from "@/api/types";
import { useWorkspace } from "@/app/session";
import { refusals, settle, type Secret } from "@/features/settings";

import { atLeastLevel } from "./levels";
import { guestInvitesQuery, pageAccessQuery, pageQuery, spacesQuery } from "./queries";
import { useGrants } from "./use-grants";

const P = "/api/workspaces/{workspace_id}/pages/{page_id}";

const gone = "This page was deleted, or it is no longer shared with you.";
const inTrash = "This page is in the trash. Restore it before you change who it is shared with.";

/** Why a change to one line of a page's list is refused, each with the way out. */
export const grantRefusals = refusals(
  [
    "last_full_access",
    "Somebody has to keep full access to this page. Give full access to someone else first.",
  ],
  [
    "inherited_access_is_wider",
    "They get more than that from the place this page is in, and a page cannot give less than it inherits. To give somebody less here, restrict this page first.",
  ],
  ["conflict", "A guest cannot have full access."],
  ["page_trashed", inTrash],
  ["not_found", gone],
);

export const modeRefusals = refusals(["page_trashed", inTrash], ["not_found", gone]);

/** Everything the share dialog of a page reads, asked for at the same time. */
export function usePageSharing(page_id: PageId) {
  const { id } = useWorkspace();
  const page = useQuery(pageQuery(id, page_id));
  const access = useQuery(pageAccessQuery(id, page_id));
  // Only somebody with full access may ask for the invites, so this waits for the page. The
  // screen that shows the button has usually loaded it already.
  const mayChange = page.data !== undefined && atLeastLevel(page.data.node.level, "full");
  const invites = useQuery({ ...guestInvitesQuery(id, page_id), enabled: mayChange });
  return { page, access, invites, mayChange };
}

export type PageSharingState = ReturnType<typeof usePageSharing>;

/** The three lists a change to a page's sharing can alter. */
function listsOf(workspace_id: WorkspaceId, page_id: PageId) {
  return [
    keys.access(workspace_id, page_id),
    keys.page(workspace_id, page_id),
    keys.pageInvites(workspace_id, page_id),
  ] as const;
}

/** Gives, changes and takes away access on a page, one line at a time. */
export function usePageGrants(page_id: PageId) {
  const { id } = useWorkspace();
  return useGrants({
    send: (grant: SetGrant) =>
      request(`PUT ${P}/access`, { path: { workspace_id: id, page_id }, body: grant }),
    lists: listsOf(id, page_id),
    handles: grantRefusals.handles,
  });
}

/** Gives the page a list of its own that stands alone. */
export function useRestrict(page_id: PageId) {
  const { id } = useWorkspace();
  const client = useQueryClient();
  return useMutation({
    mutationFn: (keep: RestrictKeep) =>
      request(`POST ${P}/access/restrict`, { path: { workspace_id: id, page_id }, body: { keep } }),
    onSettled: (_nothing, error) => settle(client, error, ...listsOf(id, page_id)),
    meta: { handles: modeRefusals.handles },
  });
}

/** Drops the page's own list, so that it is shared like the place it is in again. */
export function useInherit(page_id: PageId) {
  const { id } = useWorkspace();
  const client = useQueryClient();
  return useMutation({
    mutationFn: () => request(`POST ${P}/access/inherit`, { path: { workspace_id: id, page_id } }),
    onSettled: (_nothing, error) => settle(client, error, ...listsOf(id, page_id)),
    meta: { handles: modeRefusals.handles },
  });
}

/**
 * What a restricted page is in, in words, for the sentence about who gets access back. Without
 * a name it is still said, only less exactly: the place may be hidden from the reader.
 */
export function useParentName(page_id: PageId, enabled: boolean): string {
  const { id } = useWorkspace();
  const { data: page } = useQuery({ ...pageQuery(id, page_id), enabled });
  const placement = page?.node.placement;
  const parent_id = placement?.at === "child" ? placement.parent_id : null;
  const parent = useQuery({
    ...pageQuery(id, parent_id ?? page_id),
    enabled: enabled && parent_id !== null,
  });
  const spaces = useQuery({ ...spacesQuery(id), enabled: enabled && placement?.at === "root" });
  if (parent_id !== null) {
    const title = parent.data?.node.title;
    return title === undefined || title === "" ? "the page above this one" : `“${title}”`;
  }
  const space = spaces.data?.find((one) => one.id === page?.node.space_id);
  return space === undefined ? "the place this page is in" : `the space “${space.name}”`;
}

type Show = (secret: Secret) => void;

/** Makes a guest invite to the page. Its link goes to `show`, and is kept nowhere else. */
export function useCreateGuestInvite(page_id: PageId, show: Show) {
  const { id } = useWorkspace();
  const client = useQueryClient();
  return useMutation({
    mutationFn: async (invite: NewGuestInvite) => {
      const { link } = await request(`POST ${P}/guest-invites`, {
        path: { workspace_id: id, page_id },
        body: invite,
      });
      show({ kind: "invite_link", value: link.url, expiresAt: link.expires_at });
    },
    onSettled: (_nothing, error) => settle(client, error, keys.pageInvites(id, page_id)),
    meta: { handles: modeRefusals.handles },
  });
}

const inviteGone = "This invite is gone: somebody has revoked it in the meantime.";

export const renewRefusals = refusals(
  [
    "conflict",
    "This invite was accepted or has run out in the meantime. Make a new invite instead.",
  ],
  ["not_found", `${inviteGone} Make a new invite instead.`],
);

/** Replaces an invite's link. The old one stops working, and the new one goes to `show`. */
export function useRenewGuestLink(page_id: PageId, show: Show) {
  const { id } = useWorkspace();
  const client = useQueryClient();
  return useMutation({
    mutationFn: async (invite_id: InviteId) => {
      const link = await request(`POST ${P}/guest-invites/{invite_id}/link`, {
        path: { workspace_id: id, page_id, invite_id },
      });
      show({ kind: "invite_link", value: link.url, expiresAt: link.expires_at });
    },
    onSettled: (_nothing, error) => settle(client, error, keys.pageInvites(id, page_id)),
    meta: { handles: renewRefusals.handles },
  });
}

export const revokeRefusals = refusals(["not_found", inviteGone]);

/** Ends an invite. The line goes when the server says so, not before. */
export function useRevokeGuestInvite(page_id: PageId) {
  const { id } = useWorkspace();
  const client = useQueryClient();
  return useMutation({
    mutationFn: (invite_id: InviteId) =>
      request(`DELETE ${P}/guest-invites/{invite_id}`, {
        path: { workspace_id: id, page_id, invite_id },
      }),
    onSettled: (_nothing, error) =>
      settle(client, error, keys.pageInvites(id, page_id), keys.access(id, page_id)),
    meta: { handles: revokeRefusals.handles },
  });
}
