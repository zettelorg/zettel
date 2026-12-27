import { useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { Check, ChevronsUpDown, Plus } from "lucide-react";

import { keys } from "@/api/keys";
import type { NewWorkspaces, WorkspaceSummary } from "@/api/types";
import { Icon, Menu, MenuGroup, MenuItem, MenuSeparator, VisuallyHidden } from "@/ui";

import { useMe } from "../session";
import { WorkspaceTile } from "./nav";

export interface WorkspaceSwitcherProps {
  current: WorkspaceSummary;
  /** Asks the shell for the dialog that makes a workspace. */
  onNew: () => void;
}

interface NewWorkspaceProps {
  right: NewWorkspaces;
  onNew: () => void;
}

/** For whoever may make workspaces. Somebody who has as many as they may have is told so in its place. */
function NewWorkspace({ right, onNew }: NewWorkspaceProps) {
  switch (right.state) {
    case "only_admins":
    case "not_for_guests":
      return null;
    case "allowed":
      return (
        <>
          <MenuSeparator />
          <MenuItem icon={Plus} onClick={onNew}>
            New workspace…
          </MenuItem>
        </>
      );
    case "limit_reached":
      return (
        <>
          <MenuSeparator />
          {/* Not faded like other items that do nothing: it is there to be read. */}
          <MenuItem icon={Plus} disabled style={{ opacity: 1 }}>
            New workspace…
            <span className="block max-w-56 text-xs whitespace-normal text-ink-muted">
              {`You have made ${right.limit}, as many as one person can have. Delete one first, or ask an admin of this server.`}
            </span>
          </MenuItem>
        </>
      );
  }
}

/**
 * The name of the open workspace, at the top of the sidebar, and behind it the person's other
 * workspaces and a way to make another one.
 */
export function WorkspaceSwitcher({ current, onNew }: WorkspaceSwitcherProps) {
  const { workspaces, new_workspaces: right } = useMe();
  const client = useQueryClient();
  // Room for another one comes without news: when the files of a deleted one are gone, or an admin allows more.
  const askAgain = (open: boolean) => {
    if (open && right.state === "limit_reached") {
      void client.invalidateQueries({ queryKey: keys.session });
    }
  };
  return (
    <Menu
      onOpenChange={askAgain}
      trigger={
        <button
          type="button"
          className="flex h-9 w-full min-w-0 shrink-0 items-center gap-2 rounded-sm px-1.5 text-left text-base font-semibold hover:bg-hover data-popup-open:bg-hover"
        >
          <WorkspaceTile name={current.name} />
          <span className="min-w-0 flex-1 truncate">
            {current.name}
            <VisuallyHidden>, switch workspace</VisuallyHidden>
          </span>
          <Icon icon={ChevronsUpDown} size="sm" className="text-ink-muted" />
        </button>
      }
    >
      <MenuGroup label="Workspaces">
        {workspaces.map(({ id, name, slug }) => (
          <MenuItem key={id} render={<Link to="/w/$slug" params={{ slug }} />}>
            <span className="flex min-w-0 items-center gap-2">
              <WorkspaceTile name={name} />
              <span className="min-w-0 flex-1 truncate">{name}</span>
              {id === current.id && <Icon icon={Check} size="sm" className="text-accent-text" />}
            </span>
          </MenuItem>
        ))}
      </MenuGroup>
      <NewWorkspace right={right} onNew={onNew} />
    </Menu>
  );
}
