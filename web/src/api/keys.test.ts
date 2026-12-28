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
  const { adminUsers, adminWorkspaces, adminAudit, adminSso, adminAssistant, ...forAll } = rest;
  const { session, devices, invitePreview, ...others } = forAll;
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

  // What a tag's pages are asked for under is below the key that reaches the pages of every tag.
  expect(taggedPages(w, t).slice(0, 4)).toEqual(keys.tagged(w));
  expect(pageTags(w, p).slice(0, 3)).toEqual(keys.tags(w));

  const admin = [adminUsers, adminWorkspaces, adminAudit, adminSso, adminAssistant];
  const signIn = [session, devices, signInMethods, accountSignIn, pendingConnection, invitePreview];
  const all = [...signIn, ...admin, workspace(w), ...below];
  expect(new Set(all.map((key) => JSON.stringify(key))).size).toBe(all.length);
});
