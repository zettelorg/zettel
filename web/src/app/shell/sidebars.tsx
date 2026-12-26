import {
  ArrowLeft,
  History,
  House,
  KeyRound,
  SlidersHorizontal,
  Trash2,
  UserRound,
  Users,
} from "lucide-react";

import type { WorkspaceSummary } from "@/api/types";

import { homeWorkspace } from "../landing";
import { useMe } from "../session";
import { NavLabel, NavRow } from "./nav";
import { WorkspaceSwitcher } from "./WorkspaceSwitcher";

/** Tells the shell where a place of the sidebar is, and `null` when it is gone. */
type Place = (element: HTMLElement | null) => void;

export interface WorkspaceSidebarProps {
  workspace: WorkspaceSummary;
  actionsPlace: Place;
  treePlace: Place;
}

/**
 * The sidebar of a workspace: its switcher, what screens put into the two places, and the pages
 * that every workspace has. The pages a guest finds under the settings are few, and members are
 * not among them.
 */
export function WorkspaceSidebar({ workspace, actionsPlace, treePlace }: WorkspaceSidebarProps) {
  const { slug, role } = workspace;
  return (
    <>
      <WorkspaceSwitcher current={workspace} />
      <nav aria-label="Workspace" className="mt-1 flex flex-col gap-px">
        <NavRow to="/w/$slug" params={{ slug }} activeOptions={{ exact: true }} icon={House}>
          Home
        </NavRow>
        <div ref={actionsPlace} className="flex flex-col gap-px" />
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

/** The sidebar of the pages that belong to no workspace: the person's own, and the server's. */
export function AccountSidebar() {
  const me = useMe();
  const home = homeWorkspace(me);
  return (
    <nav aria-label="Account and server" className="flex flex-col gap-px">
      {home === undefined ? (
        <NavRow to="/no-workspace" icon={ArrowLeft} className="h-9 text-ink">
          Workspaces
        </NavRow>
      ) : (
        <NavRow
          to="/w/$slug"
          params={{ slug: home.slug }}
          icon={ArrowLeft}
          className="h-9 text-ink"
        >
          Back to {home.name}
        </NavRow>
      )}
      <NavLabel>Account</NavLabel>
      <NavRow to="/account/profile" icon={UserRound}>
        Profile
      </NavRow>
      <NavRow to="/account/security" icon={KeyRound}>
        Security
      </NavRow>
      {me.instance_role === "admin" && (
        <>
          <NavLabel>Server</NavLabel>
          <NavRow to="/admin/users" icon={Users}>
            Users
          </NavRow>
          <NavRow to="/admin/audit" icon={History}>
            Audit log
          </NavRow>
        </>
      )}
    </nav>
  );
}
