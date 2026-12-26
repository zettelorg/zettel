import type { Member, WorkspaceRole } from "@/api/types";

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

/** Whether any owner of the workspace has an account that can sign in. */
export type Owners = "can_sign_in" | "locked_out";

/**
 * What the list of members says about the owners. An admin or an owner is told whose account is
 * disabled; anybody else is not, and can do nothing about it either.
 */
export function ownersOf(members: readonly Pick<Member, "role" | "account">[]): Owners {
  const some = members.some(({ role, account }) => role === "owner" && account !== "disabled");
  return some ? "can_sign_in" : "locked_out";
}

/** What an admin may make of someone who is not an owner. */
const fromAdmin: Record<Owners, readonly WorkspaceRole[]> = {
  can_sign_in: belowOwner,
  // Nobody is left who could name an owner, so an admin may: the way out of a locked workspace.
  locked_out: everyRole,
};

/**
 * The roles `viewer` may give to someone who is `member` now, their present role included. Empty
 * when the viewer may not change that person at all, nor remove them. The server decides again:
 * only an owner grants or takes the owner role, and an admin changes people who are not owners,
 * and makes one of them an owner only while no owner can sign in.
 */
export function allowedRoles(
  viewer: WorkspaceRole,
  member: WorkspaceRole,
  owners: Owners,
): readonly WorkspaceRole[] {
  switch (viewer) {
    case "owner":
      return everyRole;
    case "admin":
      return member === "owner" ? [] : fromAdmin[owners];
    case "member":
    case "guest":
      return [];
  }
}
