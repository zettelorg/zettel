import { createLink } from "@tanstack/react-router";
import type { LucideIcon } from "lucide-react";
import type { ComponentProps, ReactNode } from "react";

import { cx, Icon, sidebarRow } from "@/ui";

interface NavAnchorProps extends ComponentProps<"a"> {
  icon: LucideIcon;
  /** What stands at the end of the row, such as a number. */
  end?: ReactNode;
}

function NavAnchor({ icon, end, className, children, ...props }: NavAnchorProps) {
  return (
    <a {...props} className={cx(sidebarRow, className)}>
      <Icon icon={icon} />
      <span className="min-w-0 flex-1 truncate">{children}</span>
      {/* The space is for a screen reader, which hears both as one name. */} {end}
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
