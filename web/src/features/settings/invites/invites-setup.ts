import { screen, within } from "@testing-library/react";
import type { UserEvent } from "@testing-library/user-event";

import type { Invite } from "@/api/types";
import { mockApi, type MockHandlers } from "@/test/api-mock";
import { daysFromNow, testId } from "@/test/ids";
import { listOf } from "@/test/lists";

import { anaAs, anInvite } from "../test-data";

/** What the tests of the invites page share: the server, three invites, and a row's menu. */
export const W = "/api/workspaces/{workspace_id}";
export const path = "/w/family/settings/invites";
export const workspace_id = testId("WorkspaceId", 1);
export const secret = "ab".repeat(32);
export const url = `https://notes.example.org/invite#${secret}`;

export const pending = anInvite();
export const expired = anInvite({
  id: testId("InviteId", 2),
  label: "Old one",
  expires_at: daysFromNow(-2),
  status: { status: "expired" },
});
export const accepted = anInvite({
  id: testId("InviteId", 3),
  label: "",
  grant: { kind: "workspace", role: "guest" },
  status: {
    status: "accepted",
    at: daysFromNow(-1),
    by: { user_id: testId("UserId", 4), display_name: "Gus" },
  },
});

export function serve(more: MockHandlers = {}) {
  let invites: Invite[] = [pending, expired, accepted];
  const api = mockApi({
    "GET /api/session": () => anaAs("admin"),
    [`GET ${W}/invites`]: () => listOf(invites),
    ...more,
  });
  return {
    api,
    change: (next: Invite[]) => {
      invites = next;
    },
  };
}

export const row = (name: string) => screen.findByRole("row", { name: new RegExp(`^${name}`) });

export async function choose(user: UserEvent, name: string, action: string) {
  await user.click(within(await row(name)).getByRole("button", { name: /^Actions for/ }));
  await user.click(await screen.findByRole("menuitem", { name: action }));
}
