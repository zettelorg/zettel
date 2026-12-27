import { useQueryClient } from "@tanstack/react-query";
import { useRouter } from "@tanstack/react-router";

import { keys } from "@/api/keys";
import type { ApiErrorCode, WorkspaceSummary } from "@/api/types";
import { addWorkspace } from "@/app/session";

import { useShown } from "./use-shown";

/** Why nobody makes a workspace here now, for the forms that asked for one. */
export const refusedWorkspace = {
  workspaces_by_admins:
    "On this server only its admins make workspaces. Ask one of them, or somebody in a workspace for an invite link.",
  workspaces_not_for_guests:
    "Whoever was only ever invited as a guest cannot make a workspace. Ask somebody in a workspace for an invite link.",
  workspace_limit:
    "You have made as many workspaces as one person can have here. Delete one that you no longer need, or ask an admin of this server.",
} as const satisfies Partial<Record<ApiErrorCode, string>>;

/** After these the page may be wrong about what the person can do, or already has. */
const outdated: ReadonlySet<ApiErrorCode | null> = new Set([
  "workspaces_by_admins",
  "workspaces_not_for_guests",
  "workspace_limit",
  "outcome_unknown",
  null,
]);

/** What both forms for a new workspace do with the answer. */
export function useWorkspaceMade() {
  const router = useRouter();
  const client = useQueryClient();
  const isShown = useShown();
  // It says how many more they may make as well.
  const askSession = () => void client.invalidateQueries({ queryKey: keys.session });
  return {
    /** Opens the workspace, unless they have gone elsewhere meanwhile. Whether they had not is the answer. */
    open: async (workspace: WorkspaceSummary): Promise<boolean> => {
      // It exists, whatever became of the form meanwhile.
      addWorkspace(workspace);
      const isWanted = isShown();
      if (isWanted) await router.navigate({ to: "/w/$slug", params: { slug: workspace.slug } });
      askSession();
      return isWanted;
    },
    failed: (code: ApiErrorCode | null): void => {
      if (outdated.has(code)) askSession();
    },
  };
}
