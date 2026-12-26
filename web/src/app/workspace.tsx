import { Outlet } from "@tanstack/react-router";
import { useEffect } from "react";

import { rememberWorkspace } from "./landing";
import { useWorkspace } from "./session";

/** Around every screen of a workspace. */
export function WorkspaceLayout() {
  const workspace = useWorkspace();
  useEffect(() => rememberWorkspace(workspace), [workspace]);
  return <Outlet />;
}

/** What `/w/$slug` itself shows. */
export function WorkspaceHome() {
  const { name } = useWorkspace();
  return (
    <main className="mx-auto max-w-measure px-gutter py-16">
      <h1 className="text-h1 leading-tight font-bold tracking-title">{name}</h1>
    </main>
  );
}
