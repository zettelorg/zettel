import type { QueryClient } from "@tanstack/react-query";
import { screen } from "@testing-library/react";

import type {
  ApiToken,
  AuditEntry,
  Group,
  Invite,
  Member,
  SessionState,
  SignInMethods,
  WorkspaceRole,
} from "@/api/types";
import { daysFromNow, testId, testTime } from "@/test/ids";
import { aWorkspace, signedIn } from "@/test/people";

/** Ana, signed in, with `role` in the workspace called Family. She is user 1. */
export function anaAs(role: WorkspaceRole): SessionState {
  return signedIn({ workspaces: [aWorkspace({ role })] });
}

/** A server where people sign in with a password only. */
export function noProviders(): SignInMethods {
  return { password: "everyone", new_accounts: "invited", providers: [], redirect_to: null };
}

export function aMember(changes: Partial<Member> = {}): Member {
  return {
    user_id: testId("UserId", 1),
    display_name: "Ana",
    email: "ana@example.org",
    role: "owner",
    joined_at: testTime("2026-11-02T09:00:00Z"),
    account: "enabled",
    ...changes,
  };
}

/** Ana the owner, Ben the admin, Cy the member and Gus the guest. */
export const family: readonly Member[] = [
  aMember(),
  aMember({
    user_id: testId("UserId", 2),
    display_name: "Ben",
    email: "ben@example.org",
    role: "admin",
  }),
  aMember({
    user_id: testId("UserId", 3),
    display_name: "Cy",
    email: "cy@example.org",
    role: "member",
  }),
  aMember({
    user_id: testId("UserId", 4),
    display_name: "Gus",
    email: "gus@example.org",
    role: "guest",
  }),
];

export function aGroup(changes: Partial<Group> = {}): Group {
  return { id: testId("GroupId", 1), name: "Design", member_ids: [], ...changes };
}

export function anInvite(changes: Partial<Invite> = {}): Invite {
  return {
    id: testId("InviteId", 1),
    grant: { kind: "workspace", role: "member" },
    label: "For Dee",
    created_at: daysFromNow(-1),
    expires_at: daysFromNow(6),
    status: { status: "pending" },
    ...changes,
  };
}

export function aToken(changes: Partial<ApiToken> = {}): ApiToken {
  return {
    id: testId("ApiTokenId", 1),
    name: "Backup script",
    scope: "read",
    last_four: "a1b2",
    created_at: daysFromNow(-10),
    last_used_at: daysFromNow(-1),
    expires_at: daysFromNow(20),
    ...changes,
  };
}

export function anEntry(n: number, changes: Partial<AuditEntry> = {}): AuditEntry {
  return {
    id: testId("AuditEntryId", n),
    at: testTime("2026-12-20T10:00:00Z"),
    actor: { user_id: testId("UserId", 1), display_name: "Ana" },
    action: "workspace_renamed",
    subject: null,
    subject_name: null,
    detail: "Family",
    ...changes,
  };
}

/**
 * Everything the query client remembers, as text: the answers of queries, and what mutations were
 * given and what they returned. A secret must not be found in it.
 */
export function remembered(client: QueryClient): string {
  const queries = client.getQueryCache().getAll();
  const mutations = client.getMutationCache().getAll();
  return JSON.stringify([
    queries.map(({ state }) => state.data),
    mutations.map(({ state }) => [state.data, state.variables, state.context]),
    Object.entries(window.localStorage),
    Object.entries(window.sessionStorage),
  ]);
}

/** A toast, by its title. An open dialog hides the rest of the page from screen readers. */
export function findToast(title: string): Promise<HTMLElement> {
  return screen.findByRole("heading", { name: title, hidden: true });
}

export function queryToast(title: string): HTMLElement | null {
  return screen.queryByRole("heading", { name: title, hidden: true });
}
