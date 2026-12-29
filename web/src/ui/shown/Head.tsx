import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";

import { Icon } from "../Icon";

import "./shown.css";

interface HeadProps {
  icon: LucideIcon;
  /** What kind of block it is. It is always there: what stands below can look like anything. */
  label: string;
  /** What is said beside that, also to a screen reader, for as long as it holds. */
  status?: string | undefined;
  /** What somebody can do with the block, where there is something. */
  children?: ReactNode;
}

/**
 * What stands above what a block shows, in the words and colours of the app: it says which part of
 * the page somebody wrote, whatever that part looks like.
 */
export function Head({ icon, label, status, children }: HeadProps) {
  return (
    <div className="blk-shown-head">
      <span className="mr-auto flex min-w-0 items-center gap-1.5 text-xs">
        <Icon icon={icon} size="sm" />
        <span className="shrink-0">{label}</span>
        <span role="status" className="truncate">
          {status}
        </span>
      </span>
      {children}
    </div>
  );
}
