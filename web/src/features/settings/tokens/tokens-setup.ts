import { screen, within } from "@testing-library/react";
import type { UserEvent } from "@testing-library/user-event";

import type { ApiToken, WorkspaceRole } from "@/api/types";
import { mockApi, type MockHandlers } from "@/test/api-mock";
import { daysFromNow, testId } from "@/test/ids";

import { anaAs, aToken } from "../test-data";

/** What the tests of the token page share: the server, three tokens, and the form. */
export const W = "/api/workspaces/{workspace_id}";
export const path = "/w/family/settings/tokens";
export const workspace_id = testId("WorkspaceId", 1);
export const secret = `ztl_pat_${"cd".repeat(32)}12345678`;

export const backup = aToken();
export const unused = aToken({
  id: testId("ApiTokenId", 2),
  name: "Importer",
  scope: "write",
  last_four: "9f0c",
  last_used_at: null,
});
export const old = aToken({
  id: testId("ApiTokenId", 3),
  name: "Old sync",
  scope: "admin",
  expires_at: daysFromNow(-3),
});

export function serve(role: WorkspaceRole, more: MockHandlers = {}) {
  let tokens: ApiToken[] = [backup, unused, old];
  const api = mockApi({
    "GET /api/session": () => anaAs(role),
    [`GET ${W}/tokens`]: () => tokens,
    ...more,
  });
  return {
    api,
    change: (next: ApiToken[]) => {
      tokens = next;
    },
  };
}

export const row = (name: string) => screen.findByRole("row", { name: new RegExp(`^${name}`) });

export async function openForm(user: UserEvent) {
  await user.click(await screen.findByRole("button", { name: "New token" }));
  return screen.findByRole("dialog", { name: "New token" });
}

export async function scopesOffered(user: UserEvent, form: HTMLElement) {
  await user.click(within(form).getByRole("combobox", { name: "What it may do" }));
  const options = within(await screen.findByRole("listbox")).getAllByRole("option");
  await user.keyboard("{Escape}");
  return options.map((option) => option.textContent);
}
