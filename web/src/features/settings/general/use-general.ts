import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useRouter } from "@tanstack/react-router";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { WorkspaceId } from "@/api/types";
import { useMe, useWorkspace } from "@/app/session";

import { refusals } from "../shared/refusals";

/** Saves a new name. The session is asked again, so that every screen shows it. */
export function useRenameWorkspace() {
  const { id } = useWorkspace();
  const client = useQueryClient();
  return useMutation({
    mutationFn: (name: string) =>
      request("PATCH /api/workspaces/{workspace_id}", {
        path: { workspace_id: id },
        body: { name },
      }),
    onSuccess: () => client.invalidateQueries({ queryKey: keys.session }),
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

/** What the screen says itself when leaving is refused. */
export function leaveRefusals(workspace: string) {
  return refusals([
    "last_owner",
    `You are the only owner of ${workspace}. Make someone else an owner first, on the Members page, then leave.`,
  ]);
}

/** Takes the person out of the workspace. It waits for the server: there is no way back in. */
export function useLeaveWorkspace() {
  const { id } = useWorkspace();
  const { user_id } = useMe();
  return useMutation({
    mutationFn: () =>
      request("DELETE /api/workspaces/{workspace_id}/members/{user_id}", {
        path: { workspace_id: id, user_id },
      }),
    onSuccess: useDeparture(id),
    meta: { handles: ["last_owner"] },
  });
}

/** Deletes the workspace for everyone. The server wants its address repeated. */
export function useDeleteWorkspace() {
  const { id, slug } = useWorkspace();
  return useMutation({
    mutationFn: () =>
      request("DELETE /api/workspaces/{workspace_id}", {
        path: { workspace_id: id },
        query: { confirm: slug },
      }),
    onSuccess: useDeparture(id),
  });
}
