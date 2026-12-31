import { screen, within } from "@testing-library/react";
import type { UserEvent } from "@testing-library/user-event";

import type { Space, WorkspaceRole } from "@/api/types";
import { mockApi, type MockHandlers } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { listOf } from "@/test/lists";
import { aWorkspace, signedIn } from "@/test/people";
import { emptySettings } from "@/test/settings";
import { ana, aSpace, family, groups, positions } from "@/test/sharing";
import { mockSockets } from "@/test/socket-mock";

export const W = "/api/workspaces/{workspace_id}";
export const S = `${W}/spaces/{space_id}`;
export const path = "/w/family/settings/spaces";

export const general = aSpace();
export const designSpace = aSpace({
  id: testId("SpaceId", 2),
  name: "Design",
  icon: "🎨",
  sort_key: positions[1],
});
export const ops = aSpace({
  id: testId("SpaceId", 3),
  name: "Ops",
  sort_key: positions[2],
  level: "view",
});
export const mine = aSpace({
  id: testId("SpaceId", 4),
  kind: { kind: "private", owner: ana },
  name: "Private",
});

/** Plays the server for the spaces page, with Ana signed in as `role`. */
export function serveSpaces(
  role: WorkspaceRole,
  spaces: Space[] = [general, designSpace, ops, mine],
  more: MockHandlers = {},
) {
  let now = spaces;
  // The sidebar listens to the workspace. Nothing is said on it here.
  mockSockets();
  const api = mockApi({
    ...emptySettings,
    "GET /api/session": () => signedIn({ workspaces: [aWorkspace({ role })] }),
    [`GET ${W}/spaces`]: () => listOf(now),
    [`GET ${W}/members`]: () => listOf(family),
    [`GET ${W}/groups`]: () => listOf(groups),
    ...more,
  });
  return {
    api,
    change: (next: Space[]) => {
      now = next;
    },
  };
}

export const row = (name: string) => screen.findByRole("row", { name: new RegExp(`^${name}`) });

export async function choose(user: UserEvent, name: string, action: string) {
  await user.click(within(await row(name)).getByRole("button", { name: `Actions for ${name}` }));
  await user.click(await screen.findByRole("menuitem", { name: action }));
}

export async function actionsOf(user: UserEvent, name: string): Promise<(string | null)[]> {
  await user.click(within(await row(name)).getByRole("button", { name: `Actions for ${name}` }));
  const items = (await screen.findAllByRole("menuitem")).map((item) => item.textContent);
  await user.keyboard("{Escape}");
  return items;
}
