import type { AccessLevel, GuestLevel, WorkspaceRole } from "@/api/types";

/** From least to most, as the server orders them. */
const rank: Record<AccessLevel, number> = { view: 0, comment: 1, edit: 2, full: 3 };

/** What a level is called wherever one is shown or chosen. */
export const levelNames: Record<AccessLevel, string> = {
  view: "Can view",
  comment: "Can comment",
  edit: "Can edit",
  full: "Full access",
};

/** What a level lets somebody do, for the line under a choice. */
export const levelMeans: Record<AccessLevel, string> = {
  view: "Reads the page.",
  comment: "Reads the page and comments on it.",
  edit: "Changes the page and adds pages below it.",
  full: "Also shares the page, restricts it and deletes it for good.",
};

const everyLevel = ["view", "comment", "edit", "full"] as const satisfies AccessLevel[];

/** A guest never gets more than edit, so a guest never shares or deletes for good. */
export const guestLevels = ["view", "comment", "edit"] as const satisfies GuestLevel[];

export function atLeastLevel(level: AccessLevel, needed: AccessLevel): boolean {
  return rank[level] >= rank[needed];
}

/** The levels that can be given to somebody with `role` in the workspace. */
export function levelsFor(role: WorkspaceRole): readonly AccessLevel[] {
  return role === "guest" ? guestLevels : everyLevel;
}

/** Those of `levels` that are not less than `least`, which somebody has anyway. */
export function levelsFrom(levels: readonly AccessLevel[], least: AccessLevel): AccessLevel[] {
  return levels.filter((level) => atLeastLevel(level, least));
}
