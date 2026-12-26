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

/** What the section of pages is called whose place the reader may not know. */
export const SHARED_WITH_ME = "Shared with me";

/** What a space is called wherever it is named: the reader's own private one is "Private". */
export function spaceLabel(space: Space, me: UserId): string {
  return isOwnSpace(space, me) ? "Private" : space.name;
}
