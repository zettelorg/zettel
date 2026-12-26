import { useQueryClient } from "@tanstack/react-query";
import { Outlet, useRouter } from "@tanstack/react-router";
import { useEffect, useMemo, useRef } from "react";

import { keys } from "@/api/keys";
import { sessionEnded, useWorkspace } from "@/app/session";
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

  // The name is only for the words at the end. A workspace that gets another name keeps its
  // connection, and the tree it has.
  const named = useRef(name);
  useEffect(() => {
    named.current = name;
  });
  useEffect(
    () =>
      live.connect((why) => {
        // The session is over: the page stays, and the dialog above it asks to sign in again.
        if (why === "signed_out") {
          sessionEnded();
          return;
        }
        // The workspace is over for the person: what was loaded of it goes, and the start page
        // asks the server where they belong now.
        showToast({ title: endings[why](named.current) });
        client.removeQueries({ queryKey: keys.workspace(id) });
        void client
          .invalidateQueries({ queryKey: keys.session, refetchType: "none" })
          .then(() => router.navigate({ to: "/" }));
      }),
    [live, client, router, id],
  );

  return (
    <LiveTree value={live}>
      <Sidebar />
      <Outlet />
    </LiveTree>
  );
}
