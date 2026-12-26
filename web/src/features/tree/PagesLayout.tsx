import { useQueryClient } from "@tanstack/react-query";
import { Outlet, useRouter } from "@tanstack/react-router";
import { useEffect, useMemo } from "react";

import { keys } from "@/api/keys";
import { useWorkspace } from "@/app/session";
import { showToast } from "@/ui";

import type { WorkspaceEnd } from "./events";
import { createLive } from "./live";
import { Sidebar } from "./Sidebar";
import { LiveTree } from "./tree";

const endings = {
  removed: (name: string) => `You are no longer a member of ${name}.`,
  deleted: (name: string) => `${name} was deleted.`,
} as const satisfies Record<WorkspaceEnd, (name: string) => string>;

/**
 * Around every screen of a workspace: the pages of the workspace, kept current for as long as one
 * of its screens is shown, and the tree of them in the sidebar.
 */
export function PagesLayout() {
  const { id, name } = useWorkspace();
  const client = useQueryClient();
  const router = useRouter();
  // Made while rendering, which asks nothing of anybody. The socket is the effect's.
  const live = useMemo(() => createLive(client, id), [client, id]);

  useEffect(
    () =>
      live.connect((why) => {
        // The workspace is over for the person: what was loaded of it goes, and the start page
        // asks the server where they belong now.
        showToast({ title: endings[why](name) });
        client.removeQueries({ queryKey: keys.workspace(id) });
        void client
          .invalidateQueries({ queryKey: keys.session, refetchType: "none" })
          .then(() => router.navigate({ to: "/" }));
      }),
    [live, client, router, id, name],
  );

  return (
    <LiveTree value={live}>
      <Sidebar />
      <Outlet />
    </LiveTree>
  );
}
