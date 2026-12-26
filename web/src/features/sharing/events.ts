import { useEffect, useRef } from "react";

import { openWorkspaceEvents, type EventHandlers } from "@/api/events";
import type { WorkspaceEvent, WorkspaceId } from "@/api/types";

/**
 * Tells `on` about everything that changes in a workspace while the screen is drawn, for a screen
 * that shows a list the tree does not keep: the trash, who a page is shared with. Each screen that
 * listens has a connection of its own. Refetch on `ready` too: it comes when the connection is
 * there, and what changed before it was never announced.
 */
export function useWorkspaceEvents(
  workspace: WorkspaceId,
  on: (event: WorkspaceEvent) => void,
): void {
  const latest = useRef(on);
  useEffect(() => {
    latest.current = on;
  });
  useEffect(() => {
    const tell = (event: WorkspaceEvent) => latest.current(event);
    // Every event by name, so that a new one stops the build here until it is passed on too.
    const handlers: EventHandlers = {
      ready: tell,
      resync: tell,
      pages_changed: tell,
      pages_removed: tell,
      tree_changed: tell,
      access_changed: tell,
      spaces_changed: tell,
      members_changed: tell,
      workspace_changed: tell,
      favorites_changed: tell,
      // The shell leaves the workspace or asks to sign in. The list here just stops changing.
      closed: () => undefined,
    };
    const events = openWorkspaceEvents(workspace, handlers);
    return () => events.close();
  }, [workspace]);
}
