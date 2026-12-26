import { useQueryClient } from "@tanstack/react-query";

import { errorCode } from "@/api/errors";
import { keys } from "@/api/keys";
import type { ApiErrorCode, SessionState, WorkspaceRole } from "@/api/types";
import { useWorkspace } from "@/app/session";

import type { Refusals } from "./refusals";

/**
 * Refusals that may be about the viewer and not about what they changed: their role was lowered,
 * or they were taken out of the workspace, which answers "not found" to everything in it.
 */
export const aboutTheViewer: readonly ApiErrorCode[] = ["forbidden", "not_found"];

/**
 * The viewer's role in this workspace as the session has it at the moment of asking, or `null`
 * when they are no longer in it. Not the role the screen was drawn with: a refusal has the
 * session asked again, and what is said about the refusal has to know the answer.
 */
export function useViewerNow(): () => WorkspaceRole | null {
  const { id } = useWorkspace();
  const client = useQueryClient();
  return () => {
    const session = client.getQueryData<SessionState>(keys.session);
    if (session?.state !== "authenticated") return null;
    return session.me.workspaces.find((one) => one.id === id)?.role ?? null;
  };
}

/**
 * Puts the one thing first that every refusal in a workspace may mean: that the viewer is no
 * longer in it. "This group is gone" would be wrong then, and so would any other sentence about
 * what they tried to change. `known` is asked only when the viewer is still there.
 */
export function useWhileHere(): (known?: Refusals) => Refusals {
  const { name } = useWorkspace();
  const viewerNow = useViewerNow();
  return (known) => ({
    explain: (error) => {
      const code = errorCode(error);
      const maybeViewer = code !== null && aboutTheViewer.includes(code);
      if (maybeViewer && viewerNow() === null) return `You are no longer in ${name}.`;
      return known?.explain(error) ?? null;
    },
  });
}
