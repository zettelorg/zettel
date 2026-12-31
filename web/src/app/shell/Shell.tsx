import { Outlet, useParams, useRouter } from "@tanstack/react-router";
import { lazy, Suspense, useCallback, useEffect, useMemo, useState } from "react";

import { BodyNotices, loadEditor } from "@/editor";
import { AppShell } from "@/ui";

import { homeWorkspace } from "../landing";
import { ShellFrame } from "../landmark";
import { type PanelPlace, PanelSlotPlace, type PanelWidth } from "../panel-slot";
import { useMe } from "../session";
import { SidebarSlotTargets } from "../sidebar-slot";
import { TopbarSlotTarget } from "../topbar-slot";
import { AccountMenu } from "./AccountMenu";
import { AwayFinder } from "./away-finder";
import { usePageIntent } from "./page-intent";
import { NoWorkspaceSidebar, WorkspaceSidebar } from "./sidebars";
import { HistoryButtons, usePlaceKept } from "./ways";

/** How long the code of the editor waits for a quiet moment at most. */
const IDLE_AT_LATEST_MS = 3000;

// With the other screens that come before a workspace, and loaded when somebody asks for it.
const NewWorkspaceDialog = lazy(async () => ({
  default: (await import("@/features/auth")).NewWorkspaceDialog,
}));

/**
 * The drawer of a narrow screen. A move to another screen closes it. Asking again for what is
 * behind the same screen does not, as after signing in above it.
 */
function useDrawer() {
  const router = useRouter();
  const [open, setOpen] = useState(false);
  useEffect(
    () =>
      router.subscribe("onResolved", ({ pathChanged }) => {
        if (pathChanged) setOpen(false);
      }),
    [router],
  );
  return [open, setOpen] as const;
}

/**
 * Fetches the code of the editor once the shell has nothing else to do, so that the first page
 * that is opened finds it there. A browser that cannot say when it is idle waits a moment instead.
 */
function useEditorAhead(): void {
  useEffect(() => {
    if ("requestIdleCallback" in window) {
      const asked = window.requestIdleCallback(loadEditor, { timeout: IDLE_AT_LATEST_MS });
      return () => window.cancelIdleCallback(asked);
    }
    const timer = setTimeout(loadEditor, IDLE_AT_LATEST_MS);
    return () => clearTimeout(timer);
  }, []);
}

/**
 * The panel beside the screen, which is there while a screen asks for it (`PanelSlot`). What is
 * drawn in it is the screen's. `room` is what the shell gets as its panel, or nothing.
 */
function usePanel() {
  const [shown, setShown] = useState<{ label: string; width: PanelWidth } | null>(null);
  const [target, setTarget] = useState<HTMLElement | null>(null);
  const show = useCallback<PanelPlace["show"]>((label, width) => {
    const mine = { label, width };
    setShown(mine);
    // Another panel can have taken the room meanwhile, and keeps it.
    return () => setShown((now) => (now === mine ? null : now));
  }, []);
  const place = useMemo<PanelPlace>(() => ({ target, show }), [target, show]);
  const room =
    shown === null
      ? {}
      : {
          panelLabel: shown.label,
          panelWidth: shown.width,
          panel: <div ref={setTarget} className="flex min-h-0 flex-1 flex-col" />,
        };
  return { place, room };
}

/**
 * The frame around every screen of someone who is signed in: sidebar, top bar, and the main area
 * that the screen is drawn in, "not found" and a failed screen included. The sidebar is that of
 * the workspace in the address. The pages of the account and the server are in no workspace, and
 * neither is an address that names none of the person's: around those it stays the sidebar of the
 * workspace they used last, so the way back is where it was.
 */
export function Shell() {
  const me = useMe();
  const { slug } = useParams({ strict: false });
  const open = me.workspaces.find((one) => one.slug === slug);
  const home = homeWorkspace(me);
  const workspace = open ?? home;
  const [drawer, setDrawer] = useDrawer();
  const [topbar, setTopbar] = useState<HTMLElement | null>(null);
  const [actions, setActions] = useState<HTMLElement | null>(null);
  const [tree, setTree] = useState<HTMLElement | null>(null);
  const targets = useMemo(() => ({ actions, tree }), [actions, tree]);
  // Here and not in the sidebar, which comes and goes with the drawer and the window's width: the
  // dialog and what was typed into it stay.
  const [creating, setCreating] = useState(false);
  const newWorkspace = useCallback(() => setCreating(true), []);
  const panel = usePanel();
  usePageIntent();
  useEditorAhead();
  usePlaceKept();

  return (
    <ShellFrame value={true}>
      <SidebarSlotTargets value={targets}>
        <TopbarSlotTarget value={topbar}>
          <PanelSlotPlace value={panel.place}>
            <AppShell
              {...panel.room}
              sidebarLabel="Workspace"
              sidebarStorageKey="sidebar"
              sidebarOpen={drawer}
              onSidebarOpenChange={setDrawer}
              sidebar={
                <>
                  <HistoryButtons place="sidebar" />
                  {workspace === undefined ? (
                    <NoWorkspaceSidebar />
                  ) : (
                    <WorkspaceSidebar
                      workspace={workspace}
                      actionsPlace={setActions}
                      treePlace={setTree}
                      onNewWorkspace={newWorkspace}
                    />
                  )}
                </>
              }
              topBar={
                <>
                  <HistoryButtons place="top bar" />
                  <div
                    ref={setTopbar}
                    className="peer flex min-w-0 flex-1 items-center gap-1.5 empty:hidden"
                  />
                  {/* Where the sidebar is a drawer, nothing else says which workspace this is. */}
                  <p className="hidden min-w-0 flex-1 truncate px-1 text-sm font-medium peer-empty:block shell:peer-empty:hidden">
                    {open?.name}
                  </p>
                  <AccountMenu />
                </>
              }
            >
              {/* Above the screen, inside what scrolls: it stays in view and covers nothing. */}
              <BodyNotices />
              <Outlet />
            </AppShell>
            {open === undefined && <AwayFinder workspace={home} />}
            {creating && (
              <Suspense>
                <NewWorkspaceDialog onClose={() => setCreating(false)} />
              </Suspense>
            )}
          </PanelSlotPlace>
        </TopbarSlotTarget>
      </SidebarSlotTargets>
    </ShellFrame>
  );
}
