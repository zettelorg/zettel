import { Outlet } from "@tanstack/react-router";
import { useEffect } from "react";

import { rememberWorkspace } from "./landing";
import { useWorkspace } from "./session";

/** Around every screen of a workspace, inside the shell. */
export function WorkspaceLayout() {
  const workspace = useWorkspace();
  useEffect(() => rememberWorkspace(workspace), [workspace]);
  return <Outlet />;
}
