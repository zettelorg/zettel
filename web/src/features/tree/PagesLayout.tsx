import { useQueryClient } from "@tanstack/react-query";
import { Outlet, useRouter } from "@tanstack/react-router";
import { useEffect, useMemo, useRef, type ReactNode } from "react";

import { keys } from "@/api/keys";
import { sessionEnded, useWorkspace } from "@/app/session";
import { askVersion, watchVersion } from "@/features/update";
import { showToast } from "@/ui";

import type { WorkspaceEnd } from "./events";
import { createLive } from "./live";
import { Sidebar } from "./Sidebar";
import { LiveTree } from "./tree";
import { useWorkspaceEvents } from "./workspace-events";

const endings = {
  removed: (name: string) => `You are no longer a member of ${name}.`,
  deleted: (name: string) => `${name} was deleted.`,
} as const satisfies Record<WorkspaceEnd, (name: string) => string>;

export interface WorkspacePagesProps {
  /**
   * Whether the screen is one of the workspace, which the person has to leave when the workspace
   * is over for them. A screen that only reads its pages stays.
   */
  leave?: boolean;
  children: ReactNode;
}

/**
 * The pages of the workspace, kept current for as long as this is drawn, for everything below
 * it. There is one of it at a time: around the screens of a workspace, or around what reads the
 * pages on a screen outside one.
 */
export function WorkspacePages({ leave = true, children }: WorkspacePagesProps) {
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
        // Who is signed in is asked anew: before the next screen, or at once for a screen that stays.
        if (!leave) void client.invalidateQueries({ queryKey: keys.session });
        else {
          void client
            .invalidateQueries({ queryKey: keys.session, refetchType: "none" })
            .then(() => router.navigate({ to: "/" }));
        }
      }),
    [live, client, router, id, leave],
  );

  return <LiveTree value={live}>{children}</LiveTree>;
}

/** The connection is gone while the server is updated, and `ready` says that it is there again. */
function VersionWatch() {
  useEffect(watchVersion, []);
  useWorkspaceEvents(({ type }) => {
    if (type === "ready") void askVersion();
  });
  return null;
}

/**
 * Around every screen of a workspace: the pages of the workspace, kept current for as long as one
 * of its screens is shown, and the tree of them in the sidebar. And whoever offers to reload once the
 * server has another version.
 */
export function PagesLayout() {
  return (
    <WorkspacePages>
      <VersionWatch />
      <Sidebar />
      <Outlet />
    </WorkspacePages>
  );
}
