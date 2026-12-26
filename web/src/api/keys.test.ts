import { expect, it } from "vitest";

import { testId } from "../test/ids";
import { keys } from "./keys";

it("puts every key of a workspace below that workspace's own", () => {
  const w = testId("WorkspaceId", 1);
  const p = testId("PageId", 2);
  const s = testId("SpaceId", 3);
  const { workspace, spaceAccess, ...inWorkspaces } = keys;
  const { page, access, pageInvites, pageFiles, backlinks, recovery, ...rest } = inWorkspaces;
  const { session, devices, adminUsers, adminAudit, adminSso, invitePreview, ...others } = rest;
  const { signInMethods, accountSignIn, pendingConnection, ...ofWorkspace } = others;
  const below = [
    ...Object.values(ofWorkspace).map((key) => key(w)),
    spaceAccess(w, s),
    ...[page, access, pageInvites, pageFiles, backlinks, recovery].map((key) => key(w, p)),
  ];
  for (const key of below) expect(key.slice(0, 2)).toEqual(workspace(w));

  const admin = [adminUsers, adminAudit, adminSso];
  const signIn = [session, devices, signInMethods, accountSignIn, pendingConnection, invitePreview];
  const all = [...signIn, ...admin, workspace(w), ...below];
  expect(new Set(all.map((key) => JSON.stringify(key))).size).toBe(all.length);
});
