import { screen } from "@testing-library/react";

import type { Group, WorkspaceRole } from "@/api/types";
import { mockApi, type MockHandlers } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { listOf } from "@/test/lists";

import { aGroup, anaAs, family } from "../test-data";

/** What the tests of the groups page share: the server, and how a row is found. */
export const W = "/api/workspaces/{workspace_id}";
export const path = "/w/family/settings/groups";
export const workspace_id = testId("WorkspaceId", 1);
export const design = testId("GroupId", 1);
export const ana = testId("UserId", 1);
export const cy = testId("UserId", 3);

export function serve(role: WorkspaceRole, more: MockHandlers = {}) {
  let groups: Group[] = [
    aGroup({ member_ids: [ana, cy] }),
    aGroup({ id: testId("GroupId", 2), name: "Writers" }),
  ];
  const api = mockApi({
    "GET /api/session": () => anaAs(role),
    [`GET ${W}/groups`]: () => listOf(groups),
    [`GET ${W}/members`]: () => listOf([...family]),
    ...more,
  });
  return {
    api,
    change: (next: Group[]) => {
      groups = next;
    },
    groups: () => groups,
  };
}

export const row = (name: string) => screen.findByRole("row", { name: new RegExp(`^${name}`) });
