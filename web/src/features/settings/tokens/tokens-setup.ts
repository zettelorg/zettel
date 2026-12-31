import { screen, within } from "@testing-library/react";
import type { UserEvent } from "@testing-library/user-event";

import type { ApiToken, WorkspaceRole } from "@/api/types";
import { mockApi, type MockHandlers } from "@/test/api-mock";
import { daysFromNow, testId } from "@/test/ids";
import { listOf } from "@/test/lists";
import { aSpace } from "@/test/pages";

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

/** The team space "Recipes", which five people read, and Ana's own private space. */
export const recipes = aSpace(1, { name: "Recipes" });
export const mine = aSpace(2, {
  name: "Ana",
  kind: { kind: "private", owner: testId("UserId", 1) },
});

/** What the page asks for besides the tokens, answered with as little as there can be. */
export const around: MockHandlers = {
  [`GET ${W}/spaces`]: () => listOf([recipes, mine]),
  [`GET ${W}/spaces/{space_id}/audience`]: ({ path: { space_id } }) =>
    space_id === recipes.id
      ? { space: "Recipes", readers: 5, guests: 1, is_public: false }
      : { space: "Ana", readers: 1, guests: 0, is_public: false },
  [`GET ${W}/token-activity`]: () => ({ items: [], next: null }),
  [`GET ${W}/token-reads`]: () => listOf([]),
};

export function serve(role: WorkspaceRole, more: MockHandlers = {}) {
  let tokens: ApiToken[] = [backup, unused, old];
  const api = mockApi({
    "GET /api/session": () => anaAs(role),
    [`GET ${W}/tokens`]: () => listOf(tokens),
    ...around,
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

/** Chooses from the menu of a token's row. */
export async function choose(user: UserEvent, token: string, item: string) {
  await user.click(within(await row(token)).getByRole("button", { name: `Actions for ${token}` }));
  await user.click(await screen.findByRole("menuitem", { name: item }));
}

const WHERE = { name: "Where may it go?" };

/** Chooses where a new token may go: a space by its name, or "The whole workspace". */
export async function chooseWhere(user: UserEvent, form: HTMLElement, place: string | RegExp) {
  await user.click(within(form).getByRole("combobox", WHERE));
  await user.click(await screen.findByRole("option", { name: place }));
}

export const EVERYWHERE = "The whole workspace";

/** Says which program is to be connected, in the guide that asks for it first. */
export async function chooseProgram(user: UserEvent, guide: HTMLElement, program: string) {
  await user.click(
    within(guide).getByRole("combobox", { name: "Which program do you want to connect?" }),
  );
  await user.click(await screen.findByRole("option", { name: program }));
}

export async function scopesOffered(user: UserEvent, form: HTMLElement) {
  await user.click(within(form).getByRole("combobox", { name: "What it may do" }));
  const options = within(await screen.findByRole("listbox")).getAllByRole("option");
  await user.keyboard("{Escape}");
  return options.map((option) => option.textContent);
}
