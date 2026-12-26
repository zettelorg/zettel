import { use, useEffect, useRef } from "react";

import type { WorkspaceEvent } from "@/api/types";

import { LiveTree } from "./tree";

/**
 * Tells `on` about what changes in the workspace while the screen is drawn, for a screen that
 * shows a list the tree does not keep, such as the trash. It listens to the one connection of the
 * workspace, which the tree keeps open, and opens none. On `ready` and `resync` every query of
 * the workspace is asked for again before `on` hears of it, so there is nothing left to do for
 * those. Outside a workspace's screens nothing is heard.
 */
export function useWorkspaceEvents(on: (event: WorkspaceEvent) => void): void {
  const live = use(LiveTree);
  const latest = useRef(on);
  useEffect(() => {
    latest.current = on;
  });
  useEffect(() => live?.listen((event) => latest.current(event)), [live]);
}
