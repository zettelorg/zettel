import { useQuery, useQueryClient } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import { leaveBrowser } from "@/app/session";
import { refusals, settle, useChange } from "@/features/settings";

/** What becomes of the person's workspaces if they delete their account now. */
export function useOwnDeletion() {
  return useQuery({
    queryKey: keys.ownDeletion,
    queryFn: ({ signal }) => request("GET /api/me/deletion", {}, signal),
    // Somebody may have been made an owner on another page since the last look.
    staleTime: 0,
  });
}

export const deletionRefusals = refusals(
  [
    "last_owner",
    "You are the only owner of a workspace that others are in. Make somebody else an owner there first.",
  ],
  [
    "last_admin",
    "You are the only admin of this server. Make somebody else an admin under Users first.",
  ],
);

/** Deletes the account, and clears this browser of it: the server has ended the session with it. */
export function useDeleteMe() {
  const client = useQueryClient();
  return useChange({
    send: () => request("DELETE /api/me", {}),
    notDone: () => "Your account was not deleted.",
    unknown: () => "We don't know if your account was deleted.",
    look: "The server did not say. Reload the page: if you have to sign in and cannot, it was.",
    known: () => deletionRefusals,
    done: leaveBrowser,
    settled: (_nothing, error) =>
      error === null ? undefined : settle(client, error, keys.ownDeletion),
  });
}
