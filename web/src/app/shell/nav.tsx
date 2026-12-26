import { createLink } from "@tanstack/react-router";
import type { LucideIcon } from "lucide-react";
import type { ComponentProps, ReactNode } from "react";

import { cx, Icon } from "@/ui";

/** One row of the sidebar. The router marks the link of the open screen as `data-status="active"`. */
export const sidebarRow =
  "flex h-row w-full min-w-0 shrink-0 items-center gap-2 rounded-sm px-1.5 text-left text-ink-muted hover:bg-hover hover:text-ink data-[status=active]:bg-selected data-[status=active]:font-semibold data-[status=active]:text-selected-ink";

interface NavAnchorProps extends ComponentProps<"a"> {
  icon: LucideIcon;
}

function NavAnchor({ icon, className, children, ...props }: NavAnchorProps) {
  return (
    <a {...props} className={cx(sidebarRow, className)}>
      <Icon icon={icon} />
      <span className="min-w-0 flex-1 truncate">{children}</span>
    </a>
  );
}

/** A link in the sidebar: `<NavRow to="/account/profile" icon={UserRound}>Profile</NavRow>`. */
export const NavRow = createLink(NavAnchor);

/** The heading of a group of rows. */
export function NavLabel({ children }: { children: ReactNode }) {
  return <p className="px-1.5 pt-4 pb-1 text-xs font-semibold text-ink-faint">{children}</p>;
}

/** The square with a workspace's first letter, wherever the workspace is named. */
export function WorkspaceTile({ name }: { name: string }) {
  return (
    <span
      aria-hidden="true"
      className="grid size-5 shrink-0 place-items-center rounded-xs bg-accent text-2xs font-bold text-on-accent"
    >
      {(Array.from(name.trim())[0] ?? "").toLocaleUpperCase()}
    </span>
  );
}
