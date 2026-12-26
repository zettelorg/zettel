import { useQuery, useQueryClient } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { Invite, NewInvite } from "@/api/types";
import { useWorkspace } from "@/app/session";

import { useChange } from "../shared/change";
import { refusals } from "../shared/refusals";
import type { Secret } from "../shared/secret";
import { settle } from "../shared/settle";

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

/** How an invite is called in a sentence: by its note, when it has one. */
export function called(invite: Pick<Invite, "label">): string {
  return invite.label === "" ? "this invite" : `“${invite.label}”`;
}

/** Makes an invite. Its link is handed to `show`; what the mutation keeps is nothing of it. */
export function useCreateInvite(show: Show) {
  const { id } = useWorkspace();
  const client = useQueryClient();
  return useChange({
    send: async (invite: NewInvite) => {
      const { link } = await request("POST /api/workspaces/{workspace_id}/invites", {
        path: { workspace_id: id },
        body: invite,
      });
      show({ kind: "invite_link", value: link.url, expiresAt: link.expires_at });
    },
    notDone: () => "The invite was not made.",
    settled: (_nothing, error) => settle(client, error, keys.invites(id)),
  });
}

const gone = "This invite is gone: someone has revoked it in the meantime.";

export const renewRefusals = refusals(
  [
    "conflict",
    "This invite was accepted or has run out in the meantime. Make a new invite instead.",
  ],
  ["not_found", `${gone} Make a new invite instead.`],
);

/** Replaces an invite's link. The old one stops working, and the new one goes to `show`. */
export function useRenewLink(show: Show) {
  const { id } = useWorkspace();
  const client = useQueryClient();
  return useChange({
    send: async (invite: Invite) => {
      const link = await request("POST /api/workspaces/{workspace_id}/invites/{invite_id}/link", {
        path: { workspace_id: id, invite_id: invite.id },
      });
      show({ kind: "invite_link", value: link.url, expiresAt: link.expires_at });
    },
    notDone: "said_by_dialog",
    settled: (_nothing, error) => settle(client, error, keys.invites(id)),
  });
}

export const revokeRefusals = refusals(
  [
    "conflict",
    "This invite has been accepted in the meantime, so there is nothing left to revoke. To take the person out again, remove them on the Members page.",
  ],
  ["not_found", gone],
);

/** What ending an invite shares, whether a dialog asked first or the row did it at once. */
function useEndInvite() {
  const { id } = useWorkspace();
  const client = useQueryClient();
  return {
    send: (invite: Invite) =>
      request("DELETE /api/workspaces/{workspace_id}/invites/{invite_id}", {
        path: { workspace_id: id, invite_id: invite.id },
      }),
    // After a refusal too: the list was out of date, and now shows why.
    settled: (_nothing: null | undefined, error: Error | null) =>
      settle(client, error, keys.invites(id), keys.members(id)),
  };
}

/** Ends an open invite, from its dialog. The row goes when the server says so, not before. */
export function useRevokeInvite() {
  return useChange({ ...useEndInvite(), notDone: "said_by_dialog" });
}

/** Takes an expired invite off the list, at once. Several can be on their way. */
export function useRemoveInvite() {
  return useChange({
    ...useEndInvite(),
    row: (invite) => invite.id,
    notDone: (invite) =>
      invite.label === ""
        ? "The invite was not removed."
        : `The invite ${called(invite)} was not removed.`,
    known: () => revokeRefusals,
    // Gone already is what was wanted. The list, asked again, shows it.
    wanted: ["not_found"],
  });
}
