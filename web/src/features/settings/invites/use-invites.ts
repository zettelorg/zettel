import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { InviteId, NewInvite } from "@/api/types";
import { useWorkspace } from "@/app/session";

import { refusals } from "../shared/refusals";
import type { Secret } from "../shared/secret";

/** Where a new link goes: into the state of the screen, and nowhere else. */
type Show = (secret: Secret) => void;

export function useInvites() {
  const { id } = useWorkspace();
  return useQuery({
    queryKey: keys.invites(id),
    queryFn: ({ signal }) =>
      request("GET /api/workspaces/{workspace_id}/invites", { path: { workspace_id: id } }, signal),
  });
}

/** Makes an invite. Its link is handed to `show`; what the mutation keeps is the invite alone. */
export function useCreateInvite(show: Show) {
  const { id } = useWorkspace();
  const client = useQueryClient();
  return useMutation({
    mutationFn: async (invite: NewInvite) => {
      const { link } = await request("POST /api/workspaces/{workspace_id}/invites", {
        path: { workspace_id: id },
        body: invite,
      });
      show({ kind: "invite_link", value: link.url, expiresAt: link.expires_at });
    },
    onSuccess: () => client.invalidateQueries({ queryKey: keys.invites(id) }),
  });
}

export const renewRefusals = refusals(
  [
    "conflict",
    "This invite was accepted or has run out in the meantime. Make a new invite instead.",
  ],
  ["not_found", "This invite is gone: someone has revoked it. Make a new invite instead."],
);

/** Replaces an invite's link. The old one stops working, and the new one goes to `show`. */
export function useRenewLink(show: Show) {
  const { id } = useWorkspace();
  const client = useQueryClient();
  return useMutation({
    mutationFn: async (invite: InviteId) => {
      const link = await request("POST /api/workspaces/{workspace_id}/invites/{invite_id}/link", {
        path: { workspace_id: id, invite_id: invite },
      });
      show({ kind: "invite_link", value: link.url, expiresAt: link.expires_at });
    },
    // After a refusal too: the list was out of date.
    onSettled: () => client.invalidateQueries({ queryKey: keys.invites(id) }),
    meta: { handles: renewRefusals.handles },
  });
}

/** Ends an invite. The row goes when the server says so, not before. */
export function useRevokeInvite() {
  const { id } = useWorkspace();
  const client = useQueryClient();
  return useMutation({
    mutationFn: (invite: InviteId) =>
      request("DELETE /api/workspaces/{workspace_id}/invites/{invite_id}", {
        path: { workspace_id: id, invite_id: invite },
      }),
    onSettled: () => client.invalidateQueries({ queryKey: keys.invites(id) }),
  });
}
