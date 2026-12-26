import { createLink } from "@tanstack/react-router";
import type { LucideIcon } from "lucide-react";
import type { ComponentProps } from "react";

import { cx, Icon, sidebarRow } from "@/ui";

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
