import { useQuery, useQueryClient } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { itemsOf } from "@/api/list";
import { request } from "@/api/request";
import type { Invite, NewInvite } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { inviteId, useRemake } from "@/features/changes";

import { useChange } from "../shared/change";
import { refusals } from "../shared/refusals";
import type { Secret } from "../shared/secret";
import { settle } from "../shared/settle";
import { useWhileHere } from "../shared/viewer";

/** Where a new link goes: into the state of the screen, and nowhere else. */
type Show = (secret: Secret) => void;

export function useInvites() {
  const { id } = useWorkspace();
  return useQuery({
    queryKey: keys.invites(id),
    queryFn: ({ signal }) =>
      itemsOf(
        request(
          "GET /api/workspaces/{workspace_id}/invites",
          { path: { workspace_id: id } },
          signal,
        ),
      ),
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
  const whileHere = useWhileHere();
  const remake = useRemake({
    idOf: inviteId,
    takeBack: (invite_id) =>
      request("DELETE /api/workspaces/{workspace_id}/invites/{invite_id}", {
        path: { workspace_id: id, invite_id },
      }),
  });
  const change = useChange({
    send: async (invite: NewInvite) => {
      const { link } = await remake.instead(() =>
        request("POST /api/workspaces/{workspace_id}/invites", {
          path: { workspace_id: id },
          body: invite,
        }),
      );
      show({ kind: "invite_link", value: link.url, expiresAt: link.expires_at });
    },
    notDone: () => "The invite was not made.",
    unknown: () => "We don't know if the invite was made.",
    known: () => whileHere(),
    settled: (_nothing, error) => settle(client, error, keys.invites(id)),
  });
  return { ...change, remakes: remake.needed };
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
  const whileHere = useWhileHere();
  return useChange({
    send: async (invite: Invite) => {
      const link = await request("POST /api/workspaces/{workspace_id}/invites/{invite_id}/link", {
        path: { workspace_id: id, invite_id: invite.id },
      });
      show({ kind: "invite_link", value: link.url, expiresAt: link.expires_at });
    },
    notDone: () => "No new link was made.",
    known: () => whileHere(renewRefusals),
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

/** What ending an invite is called for each state: an open one is revoked, the rest removed. */
const ending: Record<Invite["status"]["status"], string> = {
  pending: "revoked",
  expired: "removed",
  accepted: "removed",
};

/**
 * Ends an invite: revokes an open one, from its dialog, or takes an expired one off the list at
 * once. The row goes when the server says so, not before. Several can be on their way.
 */
export function useEndInvite() {
  const { id } = useWorkspace();
  const client = useQueryClient();
  const whileHere = useWhileHere();
  return useChange({
    send: (invite: Invite) =>
      request("DELETE /api/workspaces/{workspace_id}/invites/{invite_id}", {
        path: { workspace_id: id, invite_id: invite.id },
      }),
    row: (invite) => invite.id,
    notDone: (invite) => {
      const which = invite.label === "" ? "The invite" : `The invite ${called(invite)}`;
      return `${which} was not ${ending[invite.status.status]}.`;
    },
    unknown: (invite) => {
      const which = invite.label === "" ? "the invite" : `the invite ${called(invite)}`;
      return `We don't know if ${which} was ${ending[invite.status.status]}.`;
    },
    known: () => whileHere(revokeRefusals),
    // Gone already is what was wanted. The list, asked again, shows it.
    wanted: ["not_found"],
    // After a refusal too: the list was out of date, and now shows why.
    settled: (_nothing, error) => settle(client, error, keys.invites(id), keys.members(id)),
  });
}
