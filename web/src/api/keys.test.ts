import { expect, it } from "vitest";

import { testId } from "../test/ids";
import { keys } from "./keys";

it("puts every key of a workspace below that workspace's own", () => {
  const w = testId("WorkspaceId", 1);
  const p = testId("PageId", 2);
  const s = testId("SpaceId", 3);
  const t = testId("TagId", 4);
  const i = testId("ImportId", 5);
  const { workspace, spaceAccess, spaceAudience, ...inWorkspaces } = keys;
  const { page, access, pageInvites, pageFiles, backlinks, recovery, ...rest } = inWorkspaces;
  const { session, devices, adminUsers, adminAudit, adminSso, invitePreview, ...others } = rest;
  const { signInMethods, accountSignIn, pendingConnection, ...inOne } = others;
  const { pageTags, taggedPages, import: anImport, importItems, ...ofWorkspace } = inOne;
  const below = [
    ...Object.values(ofWorkspace).map((key) => key(w)),
    spaceAccess(w, s),
    spaceAudience(w, s),
    ...[page, access, pageInvites, pageFiles, backlinks, recovery, pageTags].map((key) =>
      key(w, p),
    ),
    taggedPages(w, t),
    ...[anImport, importItems].map((key) => key(w, i)),
  ];
  for (const key of below) expect(key.slice(0, 2)).toEqual(workspace(w));

  const admin = [adminUsers, adminAudit, adminSso];
  const signIn = [session, devices, signInMethods, accountSignIn, pendingConnection, invitePreview];
  const all = [...signIn, ...admin, workspace(w), ...below];
  expect(new Set(all.map((key) => JSON.stringify(key))).size).toBe(all.length);
});
