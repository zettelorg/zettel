import type { TokenLifetime, TokenScope, WorkspaceRole } from "@/api/types";

import { atLeast } from "../shared/roles";

/** Each scope by name, from least to most. Each one includes those before it. */
const labels: Record<TokenScope, string> = {
  read: "Read only",
  write: "Read and write",
  full: "Read, write, share and delete",
  admin: "Everything, and administer",
};

/** What a scope adds to the one before it, which is named so that nobody has to guess. */
const andAlso = (before: TokenScope, more: string) =>
  `Everything “${labels[before]}” does. ${more}`;

/** What a token with each scope may do, as a whole and not only what is new in it. */
const means: Record<TokenScope, (workspace: string) => string> = {
  read: (workspace) => `Reads what you can read in ${workspace}. Changes nothing.`,
  write: (workspace) =>
    `Reads what you can read in ${workspace}. Also makes and changes pages, moves them and puts them in the trash.`,
  full: () =>
    andAlso(
      "write",
      "Also shares pages and spaces, moves pages to where other people can read them, and deletes for good.",
    ),
  admin: () =>
    andAlso(
      "full",
      "Also does what only admins may: members, groups, the workspace's name and the audit log.",
    ),
};

export const scopes: Record<TokenScope, { label: string; means: (workspace: string) => string }> = {
  read: { label: labels.read, means: means.read },
  write: { label: labels.write, means: means.write },
  full: { label: labels.full, means: means.full },
  admin: { label: labels.admin, means: means.admin },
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
