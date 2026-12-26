import type { TokenLifetime, TokenScope, WorkspaceRole } from "@/api/types";

import { atLeast } from "../shared/roles";

/** Each scope by name, and what a token with it may do. Each one includes those before it. */
export const scopes: Record<TokenScope, { label: string; means: (workspace: string) => string }> = {
  read: {
    label: "Read only",
    means: (workspace) => `Reads what you can read in ${workspace}. Changes nothing.`,
  },
  write: {
    label: "Read and write",
    means: () => "Also makes and changes what you may: pages, comments, favourites.",
  },
  full: {
    label: "Read, write, share and delete",
    means: () =>
      "Also shares pages and spaces, moves pages to where other people can read them, and deletes for good.",
  },
  admin: {
    label: "Everything, and administer",
    means: () =>
      "Also does what only admins may: members, groups, the workspace's name and the audit log.",
  },
};

const forEveryone = ["read", "write", "full"] as const satisfies TokenScope[];
const forAdmins = [...forEveryone, "admin"] as const satisfies TokenScope[];

/** The scopes someone with `role` may give a token. The admin scope needs an admin's role. */
export function scopesFor(role: WorkspaceRole): readonly TokenScope[] {
  return atLeast(role, "admin") ? forAdmins : forEveryone;
}

export const lifetimes: Record<TokenLifetime, string> = {
  week: "7 days",
  month: "30 days",
  quarter: "90 days",
  year: "1 year",
};

export const lifetimeOrder = [
  "week",
  "month",
  "quarter",
  "year",
] as const satisfies TokenLifetime[];
