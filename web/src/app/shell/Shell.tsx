import { Outlet, useParams, useRouter } from "@tanstack/react-router";
import { useEffect, useMemo, useState } from "react";

import { AppShell } from "@/ui";

import { ShellFrame } from "../landmark";
import { useMe } from "../session";
import { SidebarSlotTargets } from "../sidebar-slot";
import { TopbarSlotTarget } from "../topbar-slot";
import { AccountMenu } from "./AccountMenu";
import { AccountSidebar, WorkspaceSidebar } from "./sidebars";

/** The drawer of a narrow screen. Any move to another screen closes it. */
function useDrawer() {
  const router = useRouter();
  const [open, setOpen] = useState(false);
  useEffect(() => router.subscribe("onResolved", () => setOpen(false)), [router]);
  return [open, setOpen] as const;
}

/**
 * The frame around every screen of someone who is signed in: sidebar, top bar, and the main area
 * that the screen is drawn in, "not found" and a failed screen included. In a workspace the
 * sidebar is the workspace's; on the pages of the account and the server, and for an address
 * that names no workspace of the person, it lists those pages and leads back.
 */
export function Shell() {
  const { workspaces } = useMe();
  const { slug } = useParams({ strict: false });
  const workspace = workspaces.find((one) => one.slug === slug);
  const [drawer, setDrawer] = useDrawer();
  const [topbar, setTopbar] = useState<HTMLElement | null>(null);
  const [actions, setActions] = useState<HTMLElement | null>(null);
  const [tree, setTree] = useState<HTMLElement | null>(null);
  const targets = useMemo(() => ({ actions, tree }), [actions, tree]);

  return (
    <ShellFrame value={true}>
      <SidebarSlotTargets value={targets}>
        <TopbarSlotTarget value={topbar}>
          <AppShell
            sidebarLabel={workspace === undefined ? "Account" : "Workspace"}
            sidebarStorageKey="sidebar"
            sidebarOpen={drawer}
            onSidebarOpenChange={setDrawer}
            sidebar={
              workspace === undefined ? (
                <AccountSidebar />
              ) : (
                <WorkspaceSidebar
                  workspace={workspace}
                  actionsPlace={setActions}
                  treePlace={setTree}
                />
              )
            }
            topBar={
              <>
                <div
                  ref={setTopbar}
                  className="peer flex min-w-0 flex-1 items-center gap-1.5 empty:hidden"
                />
                {/* Where the sidebar is a drawer, nothing else says which workspace this is. */}
                <p className="hidden min-w-0 flex-1 truncate px-1 text-sm font-medium peer-empty:block shell:peer-empty:hidden">
                  {workspace?.name}
                </p>
                <AccountMenu />
              </>
            }
          >
            <Outlet />
          </AppShell>
        </TopbarSlotTarget>
      </SidebarSlotTargets>
    </ShellFrame>
  );
}
