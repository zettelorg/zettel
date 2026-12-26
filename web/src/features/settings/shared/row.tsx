import { Ellipsis } from "lucide-react";
import type { ReactNode } from "react";

import { Avatar, IconButton, Menu, Spinner } from "@/ui";

export interface RowMenuProps {
  /** What the actions are for, by name: "Ben". It becomes "Actions for Ben". */
  subject: string;
  /** A change to the row is on its way. The button keeps its place and focus, and says so. */
  busy?: boolean;
  /** `MenuItem`s. */
  children: ReactNode;
}

/** The actions of one row behind a "more" button, named after the row for screen readers. */
export function RowMenu({ subject, busy = false, children }: RowMenuProps) {
  return (
    <span className="inline-flex items-center gap-2">
      {busy && <Spinner size="sm" label={`Saving the change to ${subject}`} />}
      <Menu align="end" trigger={<IconButton icon={Ellipsis} label={`Actions for ${subject}`} />}>
        {children}
      </Menu>
    </span>
  );
}

export interface RowTitleProps {
  title: ReactNode;
  /** A second, quieter line: an address, a count, a date. */
  detail?: ReactNode;
  /** `Badge`s after the title: "You", "Disabled". */
  badges?: ReactNode;
  /** When the row is a person: their name, for the avatar. */
  person?: string;
}

/**
 * What a row is, in its first cell: a name on one line, cut when it is too long, and up to two
 * quieter lines below. Where there is little room the avatar goes, and the name stays.
 */
export function RowTitle({ title, detail, badges, person }: RowTitleProps) {
  return (
    <span className="flex min-w-0 items-center gap-3">
      {person !== undefined && (
        <span className="hidden @md:block">
          <Avatar name={person} size="lg" decorative />
        </span>
      )}
      <span className="min-w-0 flex-1">
        {/* The name gives way, a badge does not: where both do not fit, the badges go below. */}
        <span className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 *:shrink-0">
          <span
            className="max-w-full min-w-0 shrink! truncate font-medium text-ink"
            title={typeof title === "string" ? title : undefined}
          >
            {title}
          </span>
          {badges}
        </span>
        {detail != null && (
          <span className="line-clamp-2 text-xs wrap-anywhere text-ink-muted">{detail}</span>
        )}
      </span>
    </span>
  );
}
