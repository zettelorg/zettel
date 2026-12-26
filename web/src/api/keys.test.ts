import { expect, it } from "vitest";

import { testId } from "../test/ids";
import { keys } from "./keys";

it("puts every key of a workspace below that workspace's own", () => {
  const w = testId("WorkspaceId", 1);
  const p = testId("PageId", 2);
  const s = testId("SpaceId", 3);
  const { workspace, spaceAccess, spaceAudience, page, access, pageInvites, ...rest } = keys;
  const { session, devices, adminUsers, adminAudit, adminSso, invitePreview, ...others } = rest;
  const { signInMethods, accountSignIn, pendingConnection, ...ofWorkspace } = others;
  const below = [
    ...Object.values(ofWorkspace).map((key) => key(w)),
    spaceAccess(w, s),
    spaceAudience(w, s),
    page(w, p),
    access(w, p),
    pageInvites(w, p),
  ];
  for (const key of below) expect(key.slice(0, 2)).toEqual(workspace(w));

  const admin = [adminUsers, adminAudit, adminSso];
  const signIn = [session, devices, signInMethods, accountSignIn, pendingConnection, invitePreview];
  const all = [...signIn, ...admin, workspace(w), ...below];
  expect(new Set(all.map((key) => JSON.stringify(key))).size).toBe(all.length);
});
