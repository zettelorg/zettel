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

/**
 * What a token with each scope may do, as a whole and not only what is new in it. Written from
 * the routes that need each scope: `tooling/token-scopes.test.ts` lists them and fails when the
 * API document gives one another scope, so that these words are read again. A token cannot add
 * or remove members, or make invites, with any scope.
 */
const means: Record<TokenScope, (workspace: string) => string> = {
  read: (workspace) => `Reads what you can read in ${workspace}. Changes nothing.`,
  write: (workspace) =>
    `Reads what you can read in ${workspace}. Also makes and changes pages with their files, tags and properties, and databases with their rows, comments on them, reads their older versions and puts one back, moves pages and puts them in the trash.`,
  full: () =>
    andAlso(
      "write",
      "Also shares pages and spaces, moves pages to where other people can read them, makes a database of a page, deletes for good, and brings a deleted property back.",
    ),
  admin: () =>
    andAlso(
      "full",
      "Also changes people's roles and who is in which group, makes spaces, renames the workspace, deletes tags, makes the search index anew, and reads the invites and the audit log.",
    ),
};

/**
 * What each scope lets whoever holds the token do beyond the scope before it and beyond copying
 * what it reads, for the warning about AI assistants. Nothing for a token that only reads.
 */
export const adds: Record<TokenScope, readonly string[]> = {
  read: [],
  write: ["replace or remove what is written on pages", "move pages or put them in the trash"],
  full: ["share pages and spaces with other people", "delete pages and spaces for good"],
  admin: ["change people's roles and who is in which group"],
};

/** What to know before a scope is given to an AI assistant, where there is something. */
const forAssistants: Record<TokenScope, string | null> = {
  read: null,
  write: null,
  full: "Give it to an AI assistant only for a single task, and with a short life.",
  admin: "Hardly ever what an AI assistant needs.",
};

/**
 * Whether a token with each scope can be for one space. Sharing changes who reads the pages of
 * a space, and administering is not about pages, so those are for the whole workspace only.
 */
export const fitsInSpace: Record<TokenScope, boolean> = {
  read: true,
  write: true,
  full: false,
  admin: false,
};

interface ScopeTexts {
  label: string;
  means: (workspace: string) => string;
  forAssistants: string | null;
}

export const scopes: Record<TokenScope, ScopeTexts> = {
  read: { label: labels.read, means: means.read, forAssistants: forAssistants.read },
  write: { label: labels.write, means: means.write, forAssistants: forAssistants.write },
  full: { label: labels.full, means: means.full, forAssistants: forAssistants.full },
  admin: { label: labels.admin, means: means.admin, forAssistants: forAssistants.admin },
};

/** From least to most. */
export const scopeOrder = ["read", "write", "full", "admin"] as const satisfies TokenScope[];

const forEveryone = scopeOrder.filter((scope) => scope !== "admin");
const forAdmins = scopeOrder;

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
