import { Outlet, useParams, useRouter } from "@tanstack/react-router";
import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useMemo,
  useState,
  useSyncExternalStore,
} from "react";

import type { Offered, WorkspaceId, WorkspaceSummary } from "@/api/types";
import { BodyNotices, loadEditor } from "@/editor";
import { fetched } from "@/lib/fetched-code";
import { newSpace } from "@/lib/new-space";
import { storedNames } from "@/lib/storage";
import { AppShell } from "@/ui";

import { homeWorkspace } from "../landing";
import { ShellFrame } from "../landmark";
import { type PanelPlace, PanelSlotPlace, type PanelWidth } from "../panel-slot";
import { useMe, WorkspaceScope } from "../session";
import { SidebarSlotTargets } from "../sidebar-slot";
import { TopbarSlotTarget } from "../topbar-slot";
import { AccountMenu } from "./AccountMenu";
import { AskRow } from "./ask-row";
import { AwayFinder } from "./away-finder";
import { usePageIntent } from "./page-intent";
import { NoWorkspaceSidebar, WorkspaceSidebar } from "./sidebars";
import { HistoryButtons, usePlaceKept } from "./ways";

const assistantCode = fetched(() => import("@/features/assistant"));

/** How long the code of the editor waits for a quiet moment at most. */
const IDLE_AT_LATEST_MS = 3000;

const Assistant = lazy(async () => ({ default: (await assistantCode()).Assistant }));

// With the other screens that come before a workspace, and loaded when somebody asks for it.
const NewWorkspaceDialog = lazy(async () => ({
  default: (await import("@/features/auth")).NewWorkspaceDialog,
}));

const NewSpaceDialog = lazy(async () => ({
  default: (await import("@/features/spaces")).NewSpaceDialog,
}));

/**
 * The dialog for a new space of `workspace`, whoever asked for it. It stays when the menu or the drawer that did is gone, and
 * goes with the workspace: what was typed would become a space of another one.
 */
function NewSpace({ workspace }: { workspace: WorkspaceSummary | undefined }) {
  const asked = useSyncExternalStore(newSpace.subscribe, newSpace.get);
  const here = workspace?.id;
  useEffect(() => newSpace.close, [here]);
  if (workspace === undefined || asked !== here) return null;
  return (
    <WorkspaceScope value={workspace}>
      <Suspense>
        <NewSpaceDialog onClose={newSpace.close} says />
      </Suspense>
    </WorkspaceScope>
  );
}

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

interface Panel {
  id: string;
  label: string;
  width: PanelWidth;
}

/**
 * The panel beside the screen, which is there while somebody asks for it (`PanelSlot`): the screen,
 * or the assistant. What is drawn in it is theirs. `room` is what the shell gets as its panel, or
 * nothing.
 */
function usePanel() {
  // In the order in which they were asked for. The last one is shown.
  const [asked, setAsked] = useState<readonly Panel[]>([]);
  const [target, setTarget] = useState<HTMLElement | null>(null);
  const show = useCallback<PanelPlace["show"]>((id, label, width) => {
    setAsked((all) => [...all, { id, label, width }]);
    return () => setAsked((all) => all.filter((one) => one.id !== id));
  }, []);
  const top = asked.at(-1);
  const shown = top?.id ?? null;
  const place = useMemo<PanelPlace>(() => ({ target, shown, show }), [target, shown, show]);
  const room =
    top === undefined
      ? {}
      : {
          panelLabel: top.label,
          panelWidth: top.width,
          panel: <div ref={setTarget} className="flex min-h-0 flex-1 flex-col" />,
        };
  return { place, room };
}

/**
 * The assistant, for those who can have one. Its code is loaded when somebody opens it first, or when
 * a question was being answered as this tab was loaded anew, and it stays on every screen from then
 * on: a question goes on there. The panel is that of the open workspace.
 */
function useAssistant(workspace: WorkspaceSummary | undefined, server: Offered) {
  const [openIn, setOpenIn] = useState<WorkspaceId | null>(null);
  const [isWanted, setWanted] = useState(() => storedNames("asking:", "sessionStorage").length > 0);
  const close = useCallback(() => setOpenIn(null), []);
  const here = workspace === undefined || workspace.role === "guest" ? null : workspace.id;
  if (server === "off") return { row: null, assistant: null };
  const isShown = here !== null && openIn === here;
  const toggle = () => {
    setWanted(true);
    setOpenIn(isShown ? null : here);
  };
  return {
    row: here === null ? null : <AskRow open={isShown} onToggle={toggle} />,
    assistant: isWanted && (
      <Suspense>
        <Assistant here={here} open={isShown} onClose={close} />
      </Suspense>
    ),
  };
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
  const { row, assistant } = useAssistant(open, me.ai);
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
                      ask={row}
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
            {assistant}
            {open === undefined && <AwayFinder workspace={home} />}
            <NewSpace workspace={workspace} />
            {creating && (
              <Suspense>
                <NewWorkspaceDialog present={workspace} onClose={() => setCreating(false)} />
              </Suspense>
            )}
          </PanelSlotPlace>
        </TopbarSlotTarget>
      </SidebarSlotTargets>
    </ShellFrame>
  );
}
