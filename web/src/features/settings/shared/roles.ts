import type { WorkspaceRole } from "@/api/types";

/** From least to most, as the server orders them. */
const rank: Record<WorkspaceRole, number> = { guest: 0, member: 1, admin: 2, owner: 3 };

export const roleNames: Record<WorkspaceRole, string> = {
  guest: "Guest",
  member: "Member",
  admin: "Admin",
  owner: "Owner",
};

/** What each role may do, in the words of the screens that offer it. */
export const roleMeans: Record<WorkspaceRole, string> = {
  guest: "Sees only the pages that are shared with them by name.",
  member: "Reads and writes in the spaces they belong to.",
  admin: "Also manages members, groups, invites and spaces.",
  owner: "Also names other owners and can delete the workspace.",
};

export function atLeast(role: WorkspaceRole, needed: WorkspaceRole): boolean {
  return rank[role] >= rank[needed];
}

const everyRole = ["guest", "member", "admin", "owner"] as const satisfies WorkspaceRole[];
const belowOwner = ["guest", "member", "admin"] as const satisfies WorkspaceRole[];

/**
 * The roles `viewer` may give to someone who is `member` now, their present role included. Empty
 * when the viewer may not change that person at all, nor remove them. The server decides again:
 * only an owner grants or takes the owner role, and an admin changes people who are not owners.
 *
 * One rule of the server is not here, because the list of members does not say whose account is
 * disabled: with no owner left who can sign in, an admin may make a member an owner.
 */
export function allowedRoles(
  viewer: WorkspaceRole,
  member: WorkspaceRole,
): readonly WorkspaceRole[] {
  switch (viewer) {
    case "owner":
      return everyRole;
    case "admin":
      return member === "owner" ? [] : belowOwner;
    case "member":
    case "guest":
      return [];
  }
}
