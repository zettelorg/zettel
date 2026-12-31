import type { ReactNode } from "react";
import { House, Inbox, SlidersHorizontal, Trash2 } from "lucide-react";

import type { WorkspaceSummary } from "@/api/types";

import { NavRow } from "./nav";
import { UnreadCount } from "./unread";
import { WorkspaceSwitcher } from "./WorkspaceSwitcher";

/** Tells the shell where a place of the sidebar is, and `null` when it is gone. */
type Place = (element: HTMLElement | null) => void;

export interface WorkspaceSidebarProps {
  workspace: WorkspaceSummary;
  actionsPlace: Place;
  treePlace: Place;
  onNewWorkspace: () => void;
  /** The row that opens the assistant, where there can be one. */
  ask?: ReactNode;
}

/**
 * The sidebar of a workspace: its switcher, what screens put into the two places, and the pages
 * that every workspace has. The pages a guest finds under the settings are few, and members are
 * not among them.
 */
export function WorkspaceSidebar({
  workspace,
  actionsPlace,
  treePlace,
  onNewWorkspace,
  ask,
}: WorkspaceSidebarProps) {
  const { slug, role } = workspace;
  return (
    <>
      <WorkspaceSwitcher current={workspace} onNew={onNewWorkspace} />
      <nav aria-label="Workspace" className="mt-1 flex flex-col gap-px">
        <NavRow to="/w/$slug" params={{ slug }} activeOptions={{ exact: true }} icon={House}>
          Home
        </NavRow>
        <NavRow
          to="/w/$slug/inbox"
          params={{ slug }}
          icon={Inbox}
          end={<UnreadCount workspace={workspace.id} />}
        >
          Inbox
        </NavRow>
        <div ref={actionsPlace} className="flex flex-col gap-px" />
        {ask}
      </nav>
      <div ref={treePlace} className="flex min-h-4 flex-1 flex-col" />
      <nav aria-label="Trash and settings" className="flex flex-col gap-px">
        <NavRow to="/w/$slug/trash" params={{ slug }} icon={Trash2}>
          Trash
        </NavRow>
        <NavRow to="/w/$slug/settings" params={{ slug }} icon={SlidersHorizontal}>
          {role === "guest" ? "Settings" : "Settings and members"}
        </NavRow>
      </nav>
    </>
  );
}

/** The sidebar of someone who is in no workspace, and so only has the pages of their account. */
export function NoWorkspaceSidebar() {
  return (
    <nav aria-label="Workspace" className="flex flex-col gap-px">
      <NavRow to="/no-workspace" icon={House}>
        No workspace yet
      </NavRow>
    </nav>
  );
}
