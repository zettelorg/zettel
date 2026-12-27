import { Link } from "@tanstack/react-router";
import type { ReactNode } from "react";

import type { Tag as WireTag, TagId } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { cx, Tag } from "@/ui";

export interface TagChipProps {
  tag: Pick<WireTag, "name" | "color">;
  /** The tag whose page the chip leads to. Without one it is only a label. */
  to?: TagId | undefined;
  /** Shows the button that takes the tag off whatever the chip stands on. */
  onRemove?: (() => void) | undefined;
  /** It is the one that the next key takes off: drawn with a ring. */
  marked?: boolean;
  className?: string;
}

function ChipLink({ to, children }: { to: TagId; children: ReactNode }) {
  const { slug } = useWorkspace();
  return (
    <Link
      to="/w/$slug/tags/$tagId"
      params={{ slug, tagId: to }}
      className="rounded-full outline-offset-4 hover:underline"
    >
      {children}
    </Link>
  );
}

/**
 * A tag, as it is shown wherever one is: its name in its colour. A long name is cut off, and
 * read in full by whoever points at it. The name runs in the direction of its own script.
 */
export function TagChip({ tag, to, onRemove, marked = false, className }: TagChipProps) {
  const name = <bdi title={tag.name}>{tag.name}</bdi>;
  const removal =
    onRemove === undefined ? {} : { onRemove, removeLabel: `Remove the tag ${tag.name}` };
  return (
    <Tag
      color={tag.color}
      className={cx(marked && "outline-2 outline-offset-1 outline-accent-text", className)}
      {...removal}
    >
      {to === undefined ? name : <ChipLink to={to}>{name}</ChipLink>}
    </Tag>
  );
}
