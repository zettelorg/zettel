import { Link } from "@tanstack/react-router";
import { Check, ChevronsUpDown, Plus } from "lucide-react";
import { lazy, Suspense, useState } from "react";

import type { WorkspaceSummary } from "@/api/types";
import { Icon, Menu, MenuGroup, MenuItem, MenuSeparator, VisuallyHidden } from "@/ui";

import { useMe } from "../session";
import { WorkspaceTile } from "./nav";

// With the other screens that come before a workspace, and loaded when somebody asks for it.
const NewWorkspaceDialog = lazy(async () => ({
  default: (await import("@/features/auth")).NewWorkspaceDialog,
}));

/**
 * The name of the open workspace, at the top of the sidebar, and behind it the person's other
 * workspaces. An admin of the server can make another one from here.
 */
export function WorkspaceSwitcher({ current }: { current: WorkspaceSummary }) {
  const { workspaces, instance_role: role } = useMe();
  const [creating, setCreating] = useState(false);
  return (
    <>
      <Menu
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
        {role === "admin" && (
          <>
            <MenuSeparator />
            <MenuItem icon={Plus} onClick={() => setCreating(true)}>
              New workspace…
            </MenuItem>
          </>
        )}
      </Menu>
      {creating && (
        <Suspense>
          <NewWorkspaceDialog onClose={() => setCreating(false)} />
        </Suspense>
      )}
    </>
  );
}
