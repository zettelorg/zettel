import { useQueryClient } from "@tanstack/react-query";
import { useRouter } from "@tanstack/react-router";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { WorkspaceId } from "@/api/types";
import { useMe, useWorkspace } from "@/app/session";

import { useChange } from "../shared/change";
import { refusalsAbout } from "../shared/refusals";
import { settle } from "../shared/settle";
import { useWhileHere } from "../shared/viewer";

/** Saves a new name. The session is asked again, so that every screen shows it. */
export function useRenameWorkspace() {
  const { id } = useWorkspace();
  const client = useQueryClient();
  const whileHere = useWhileHere();
  return useChange({
    send: (name: string) =>
      request("PATCH /api/workspaces/{workspace_id}", {
        path: { workspace_id: id },
        body: { name },
      }),
    notDone: (name) => `The workspace was not renamed to ${name}.`,
    unknown: (name) => `We don't know if the workspace was renamed to ${name}.`,
    known: () => whileHere(),
    settled: (_workspace, error) => settle(client, error, keys.session),
  });
}

/**
 * For after the person has left a workspace, or deleted it: forgets what was loaded of it and goes
 * to the start, which asks the server where the person belongs now. The screen stays until then.
 */
function useDeparture(workspace: WorkspaceId) {
  const client = useQueryClient();
  const router = useRouter();
  return async () => {
    client.removeQueries({ queryKey: keys.workspace(workspace) });
    await client.invalidateQueries({ queryKey: keys.session, refetchType: "none" });
    await router.navigate({ to: "/" });
  };
}

/** What the screen says itself when leaving is refused, about the workspace by name. */
export const leaveRefusals = refusalsAbout<string>([
  "last_owner",
  (workspace) =>
    `You are the only owner of ${workspace}. Make someone else an owner first, on the Members page, then leave.`,
]);

/** Takes the person out of the workspace. It waits for the server: there is no way back in. */
export function useLeaveWorkspace() {
  const { id, name } = useWorkspace();
  const { user_id } = useMe();
  const client = useQueryClient();
  const whileHere = useWhileHere();
  return useChange({
    send: () =>
      request("DELETE /api/workspaces/{workspace_id}/members/{user_id}", {
        path: { workspace_id: id, user_id },
      }),
    notDone: () => `You are still in ${name}.`,
    known: () => whileHere(leaveRefusals.about(name)),
    done: useDeparture(id),
    settled: (_nothing, error) => settle(client, error),
  });
}

/** Deletes the workspace for everyone. The server wants its address repeated. */
export function useDeleteWorkspace() {
  const { id, slug, name } = useWorkspace();
  const client = useQueryClient();
  const whileHere = useWhileHere();
  return useChange({
    send: () =>
      request("DELETE /api/workspaces/{workspace_id}", {
        path: { workspace_id: id },
        query: { confirm: slug },
      }),
    notDone: () => `${name} was not deleted.`,
    unknown: () => `We don't know if ${name} was deleted.`,
    known: () => whileHere(),
    done: useDeparture(id),
    // Refused for lack of rights: somebody has taken the owner's role away meanwhile.
    settled: (_nothing, error) => settle(client, error),
  });
}
