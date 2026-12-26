import { vi } from "vitest";

import { request } from "../api/request";
import type { Group, Member, Page, Space, WorkspaceRole } from "../api/types";
import type { MockHandlers } from "./api-mock";
import { testId, testTime } from "./ids";

const W = "/api/workspaces/{workspace_id}";

/**
 * What the spaces, the trash and the pages without an owner ask for when they open, answered with
 * nothing. For a test that is about something else and only passes through one of them. The trash
 * also listens to the workspace: call `mockSockets()` in a test that opens it.
 */
export const emptySharing: MockHandlers = {
  [`GET ${W}/spaces`]: () => [],
  [`GET ${W}/trash`]: () => [],
  [`GET ${W}/orphans`]: () => [],
};

/** The workspace Family, as `aWorkspace()` makes it. */
export const workspace_id = testId("WorkspaceId", 1);

/** Ana is user 1, and the one at the screen. */
export const ana = testId("UserId", 1);
export const ben = testId("UserId", 2);
export const cy = testId("UserId", 3);
export const gus = testId("UserId", 4);
export const design = testId("GroupId", 1);
export const general = testId("SpaceId", 1);
export const page_id = testId("PageId", 10);

/**
 * Positions come from the server only, so nothing in the app can make one. This asks a stand-in
 * for three, in order, the way the app gets them.
 */
async function threePositions(): Promise<
  [Space["position"], Space["position"], Space["position"]]
> {
  const answer = ["a0", "a1", "a2"].map((position) => ({ position }));
  vi.stubGlobal("fetch", () => Promise.resolve(Response.json(answer)));
  const [first, second, third] = await request("GET /api/workspaces/{workspace_id}/spaces", {
    path: { workspace_id },
  });
  vi.unstubAllGlobals();
  if (first === undefined || second === undefined || third === undefined) {
    throw new Error("the stand-in answered with too few positions");
  }
  return [first.position, second.position, third.position];
}

/** Three positions, in order. */
export const positions = await threePositions();

function aMember(user_id: Member["user_id"], display_name: string, role: WorkspaceRole): Member {
  return {
    user_id,
    display_name,
    email: `${display_name.toLowerCase()}@example.org`,
    role,
    joined_at: testTime("2026-11-02T09:00:00Z"),
    account: null,
  };
}

/** Ana the owner, Ben the admin, Cy the member and Gus the guest. */
export const family: Member[] = [
  aMember(ana, "Ana", "owner"),
  aMember(ben, "Ben", "admin"),
  aMember(cy, "Cy", "member"),
  aMember(gus, "Gus", "guest"),
];

/** The group Design, with Ben and Cy in it. */
export const groups: Group[] = [{ id: design, name: "Design", member_ids: [ben, cy] }];

/** The team space General, with full access for whoever reads it. */
export function aSpace(changes: Partial<Space> = {}): Space {
  return {
    id: general,
    kind: { kind: "team" },
    name: "General",
    icon: null,
    position: positions[0],
    level: "full",
    ...changes,
  };
}

/** "Plan", a page under "Roadmap" in the space General, with full access for whoever reads it. */
export function aPage(changes: Partial<Page["node"]> = {}): Page {
  return {
    node: {
      id: page_id,
      space_id: general,
      placement: { at: "child", parent_id: testId("PageId", 9) },
      position: null,
      title: "Plan",
      icon: null,
      level: "full",
      updated_at: testTime("2026-12-20T10:00:00Z"),
      ...changes,
    },
    state: { state: "live" },
    created_by: { user_id: ana, display_name: "Ana" },
    created_at: testTime("2026-12-01T10:00:00Z"),
  };
}
