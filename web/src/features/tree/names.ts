import type { AccessLevel, Space, UserId } from "@/api/types";

/** Whether a level lets the reader change a page, or put pages into a space. */
export const canEdit = {
  view: false,
  comment: false,
  edit: true,
  full: true,
} as const satisfies Record<AccessLevel, boolean>;

/** What a page without a title is called wherever it is listed. */
export const UNTITLED = "Untitled";

/** Whether `space` is the reader's own private one. */
export function isOwnSpace(space: Space, me: UserId): boolean {
  return space.kind.kind === "private" && space.kind.owner === me;
}
