import { screen, within } from "@testing-library/react";
import type { UserEvent } from "@testing-library/user-event";

import type { Member, UserId, WorkspaceRole } from "@/api/types";
import { mockApi, type MockHandlers } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { listOf } from "@/test/lists";
import { passwordOnly } from "@/test/sign-in";

import { anaAs, family } from "../test-data";

/** What the tests of the members page share: the server, and how a row is found and used. */
export const W = "/api/workspaces/{workspace_id}";
export const path = "/w/family/settings/members";
export const workspace_id = testId("WorkspaceId", 1);
export const ana = testId("UserId", 1);
export const ben = testId("UserId", 2);

export function serve(role: WorkspaceRole, more: MockHandlers = {}) {
  let members: readonly Member[] = family.map((member) =>
    member.user_id === ana ? { ...member, role } : member,
  );
  const api = mockApi({
    "GET /api/session": () => anaAs(role),
    "GET /api/auth/methods": passwordOnly,
    [`GET ${W}/members`]: () => listOf([...members]),
    ...more,
  });
  return {
    api,
    change: (next: readonly Member[]) => {
      members = next;
    },
    /** The list as the server would have it after giving `user` this role. */
    give: (user: UserId, to: WorkspaceRole) => {
      members = members.map((member) =>
        member.user_id === user ? { ...member, role: to } : member,
      );
      const changed = members.find((member) => member.user_id === user);
      if (changed === undefined) throw new Error("no such member");
      return changed;
    },
  };
}

export const row = (name: string) => screen.findByRole("row", { name: new RegExp(`^${name}`) });
export const roleOf = async (name: string) =>
  within(await row(name)).getByRole("combobox", { name: `Role of ${name}` });

export async function pick(user: UserEvent, name: string, option: string) {
  await user.click(await roleOf(name));
  await user.click(await screen.findByRole("option", { name: option }));
}

export async function optionsFor(user: UserEvent, name: string) {
  await user.click(await roleOf(name));
  const options = within(await screen.findByRole("listbox")).getAllByRole("option");
  await user.keyboard("{Escape}");
  return options.map((option) => option.textContent);
}

export async function askToRemove(user: UserEvent, name: string) {
  await user.click(within(await row(name)).getByRole("button", { name: `Actions for ${name}` }));
  await user.click(await screen.findByRole("menuitem", { name: "Remove from workspace…" }));
  return screen.findByRole("alertdialog", { name: `Remove ${name} from Family?` });
}
