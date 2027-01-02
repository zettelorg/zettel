import { expect, it } from "vitest";

import { testId } from "../test/ids";
import { assistantSettingsKeys } from "./assistant-settings-keys";
import { keys } from "./keys";
import { talkKeys } from "./talk-keys";

it("puts every key of a workspace below that workspace's own", () => {
  const w = testId("WorkspaceId", 1);
  const p = testId("PageId", 2);
  const s = testId("SpaceId", 3);
  const t = testId("TagId", 4);
  const i = testId("ImportId", 5);
  const { workspace, spaceAccess, spaceAudience, ...inWorkspaces } = keys;
  const { page, access, pageInvites, backlinks, recovery, ...withLinks } = inWorkspaces;
  const { publicLink, linkPreviews, threads, ...ofPages } = withLinks;
  const { pageText, versions, versionChanges, ...rest } = ofPages;
  const { adminUsers, adminWorkspaces, adminAudit, adminSso, adminSsoRules, ...andMore } = rest;
  const { adminScim, ...forAll } = andMore;
  const { session, info, devices, invitePreview, ownDeletion, userDeletion, ...others } = forAll;
  const { signInMethods, accountSignIn, pendingConnection, appQuestion, ...inOne } = others;
  const { pageTags, taggedPages, import: anImport, importItems, ...withValues } = inOne;
  const { pageProperties, database, rows, ...ofWorkspace } = withValues;
  const below = [
    ...Object.values(ofWorkspace).map((key) => key(w)),
    spaceAccess(w, s),
    spaceAudience(w, s),
    ...[page, access, pageInvites, backlinks, recovery, pageTags, publicLink].map((key) =>
      key(w, p),
    ),
    threads(w, p),
    linkPreviews(w, p),
    ...[pageText, versions, pageProperties, database, rows].map((key) => key(w, p)),
    versionChanges(w, p, testId("VersionId", 6), "before"),
    versionChanges(w, p, testId("VersionId", 6), "now"),
    taggedPages(w, t),
    ...[anImport, importItems].map((key) => key(w, i)),
  ];
  for (const key of below) expect(key.slice(0, 2)).toEqual(workspace(w));

  // What a tag's pages are asked for under is below the key that reaches the pages of every tag.
  expect(taggedPages(w, t).slice(0, 4)).toEqual(keys.tagged(w));
  expect(pageTags(w, p).slice(0, 3)).toEqual(keys.tags(w));
  // Everything about properties is below one key, and what pages have of them below another.
  expect(pageProperties(w, p).slice(0, 4)).toEqual(keys.valued(w));
  expect(rows(w, p).slice(0, 5)).toEqual(database(w, p));
  for (const key of [keys.valued(w), keys.databases(w), database(w, p)]) {
    expect(key.slice(0, 3)).toEqual(keys.properties(w));
  }

  const admin = [
    ...[adminUsers, adminWorkspaces, adminAudit],
    ...[adminSso, adminSsoRules, adminScim, assistantSettingsKeys.ofServer],
  ];
  const signIn = [
    ...[session, info, devices, signInMethods],
    ...[ownDeletion, userDeletion(testId("UserId", 7))],
    ...[accountSignIn, pendingConnection, appQuestion, invitePreview],
  ];
  const all = [...signIn, ...admin, workspace(w), ...below];
  expect(new Set(all.map((key) => JSON.stringify(key))).size).toBe(all.length);
});

it("puts what is read of the versions of a page below the page, and below its list of them", () => {
  const w = testId("WorkspaceId", 1);
  const p = testId("PageId", 2);
  const one = keys.versionChanges(w, p, testId("VersionId", 6), "now");
  expect(one.slice(0, 4)).toEqual(keys.page(w, p));
  expect(one.slice(0, 5)).toEqual(keys.versions(w, p));
});

it("puts the settings of the assistant below what it is for the reader", () => {
  const w = testId("WorkspaceId", 1);
  expect(assistantSettingsKeys.ofWorkspace(w).slice(0, 3)).toEqual(keys.assistant(w));
});

it("puts the conversations with the assistant there, too", () => {
  const w = testId("WorkspaceId", 1);
  const talk = testId("AiConversationId", 2);
  const below = [
    talkKeys.all(w),
    talkKeys.one(w, talk),
    talkKeys.turn(w, talk, testId("AiTurnId", 3)),
  ];
  for (const key of below) expect(key.slice(0, 2)).toEqual(keys.workspace(w));
  expect(new Set(below.map((key) => key[2])).size).toBe(below.length);
});
