import { expect, it } from "vitest";

import { testId } from "../test/ids";
import { keys } from "./keys";

it("puts every key of a workspace below that workspace's own", () => {
  const w = testId("WorkspaceId", 1);
  const p = testId("PageId", 2);
  const s = testId("SpaceId", 3);
  const { workspace, spaceAccess, page, access, pageInvites, ...rest } = keys;
  const { session, devices, adminUsers, adminAudit, invitePreview, ...ofWorkspace } = rest;
  const below = [
    ...Object.values(ofWorkspace).map((key) => key(w)),
    spaceAccess(w, s),
    page(w, p),
    access(w, p),
    pageInvites(w, p),
  ];
  for (const key of below) expect(key.slice(0, 2)).toEqual(workspace(w));

  const all = [session, devices, adminUsers, adminAudit, invitePreview, workspace(w), ...below];
  expect(new Set(all.map((key) => JSON.stringify(key))).size).toBe(all.length);
});
