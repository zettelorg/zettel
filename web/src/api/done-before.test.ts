import { describe, expect, it } from "vitest";

import { apiFailure, mockApi } from "@/test/api-mock";
import { testId, testSlug, testTime } from "@/test/ids";
import { listOf } from "@/test/lists";
import { aNode, pagesInTrash } from "@/test/pages";
import { aPerson, signedIn } from "@/test/people";
import { aPublicLink } from "@/test/sharing";
import { aPage } from "@/test/workspace";

import { ApiError, DoneBefore, errorCode, errorMessage } from "./errors";
import { AnswerLost, unknownOutcome, wasRefused } from "./outcome";
import { request } from "./request";
import type { Comment, CommentBody, CommentId, Thread, Unread } from "./types";

const W = "/api/workspaces/{workspace_id}";
const workspace_id = testId("WorkspaceId", 1);
const page_id = testId("PageId", 7);

const failureOf = (sent: Promise<unknown>) => sent.catch((error: unknown) => error);
const page = aPage(aNode(7));

const newPage = {
  space_id: testId("SpaceId", 1),
  title: "Soup",
} as const;

describe("a change that the server has made before", () => {
  it("answers with the page that it made", async () => {
    const api = mockApi({
      [`POST ${W}/pages`]: () => apiFailure("already_done", { made: { kind: "page", page_id } }),
      [`GET ${W}/pages/{page_id}`]: () => page,
    });
    const path = { workspace_id };
    expect(await request(`POST ${W}/pages`, { path, body: newPage })).toEqual(page);
    expect(api.calls(`GET ${W}/pages/{page_id}`)[0]?.path).toEqual({ workspace_id, page_id });
    // The change itself is not sent again.
    expect(api.calls(`POST ${W}/pages`)).toHaveLength(1);
  });

  it("answers with what it changed, which its address names", async () => {
    mockApi({
      [`PATCH ${W}/pages/{page_id}`]: () => apiFailure("already_done"),
      [`GET ${W}/pages/{page_id}`]: () => page,
      "PATCH /api/me": () => apiFailure("already_done"),
      "GET /api/session": () => signedIn(),
    });
    const path = { workspace_id, page_id };
    const body = { icon: "" } as const;
    expect(await request(`PATCH ${W}/pages/{page_id}`, { path, body })).toEqual(page);
    expect(await request("PATCH /api/me", { body: { display_name: "Ana" } })).toEqual(aPerson());
  });

  it("answers with nothing where the answer has nothing in it", async () => {
    mockApi({ [`DELETE ${W}/pages/{page_id}`]: () => apiFailure("already_done") });
    const path = { workspace_id, page_id };
    expect(await request(`DELETE ${W}/pages/{page_id}`, { path })).toBeNull();
  });

  it("says again how many pages a copy leaves out", async () => {
    const made = { kind: "copy", page_id, skipped_restricted: 2 } as const;
    mockApi({
      [`POST ${W}/pages/{page_id}/duplicate`]: () => apiFailure("already_done", { made }),
      [`GET ${W}/pages/{page_id}`]: () => page,
    });
    const path = { workspace_id, page_id: testId("PageId", 1) };
    const copy = request(`POST ${W}/pages/{page_id}/duplicate`, {
      path,
      body: { subpages: "all" },
    });
    expect(await copy).toEqual({ ...page, skipped_restricted: 2 });
  });

  it("reads which of the pages are in the trash by themselves, and which went along", async () => {
    const [alone, along] = [testId("PageId", 1), testId("PageId", 2)];
    const { pages } = pagesInTrash({ page_ids: [testId("PageId", 9), alone] });
    mockApi({
      [`POST ${W}/trash`]: () => apiFailure("already_done"),
      [`GET ${W}/trash`]: () => ({ items: pages, next: null }),
    });
    const sent = { path: { workspace_id }, body: { page_ids: [along, alone] } };
    const told = await request(`POST ${W}/trash`, sent);
    expect(told.pages.map(({ id }) => id)).toEqual([alone]);
    expect(told.went_along).toEqual([along]);
  });

  it("finds the preview of a link in the parts of a list", async () => {
    const preview = (number: number) => ({
      id: testId("LinkPreviewId", number),
      href: `https://example.org/${number}`,
      state: "waiting" as const,
      shown: null,
    });
    const [first, second] = [preview(1), preview(2)];
    mockApi({
      [`POST ${W}/pages/{page_id}/link-previews`]: () => apiFailure("already_done"),
      [`GET ${W}/pages/{page_id}/link-previews`]: ({ query }) =>
        query["after"] === undefined
          ? { items: [first], next: first.id }
          : { items: [second], next: null },
    });
    const path = { workspace_id, page_id };
    const ask = (href: string) =>
      request(`POST ${W}/pages/{page_id}/link-previews`, { path, body: { href } });
    expect(await ask(second.href)).toEqual(second);
    expect(await failureOf(ask("https://example.org/3"))).toBeInstanceOf(Error);
  });

  it("takes no newer title for the one that was sent, if it matters which", async () => {
    mockApi({
      [`PATCH ${W}/pages/{page_id}`]: () => apiFailure("already_done"),
      [`GET ${W}/pages/{page_id}`]: () => page,
    });
    const path = { workspace_id, page_id };
    const send = (title: string, expected?: string[]) =>
      request(`PATCH ${W}/pages/{page_id}`, {
        path,
        body: { title, ...(expected && { expected_titles: expected }) },
      }).catch((error: unknown) => errorCode(error));
    expect(await send("Soup", ["Plan"])).toBe("title_changed");
    // The server trims it.
    expect(await send(` ${page.title} `, ["Plan"])).toEqual(page);
    // The last title wins, and is there now.
    expect(await send("Soup")).toEqual(page);
  });

  it("says which of the lost things another one takes the place of", async () => {
    mockApi({
      [`POST ${W}/invites/{invite_id}/link`]: () => apiFailure("already_done"),
      [`POST ${W}/invites`]: () => apiFailure("already_done"),
      [`PATCH ${W}/groups/{group_id}`]: () => apiFailure("already_done"),
      [`GET ${W}/groups`]: () => listOf([]),
      "POST /api/workspaces": () => apiFailure("already_done"),
    });
    const words = async (sent: Promise<unknown>) => errorMessage(await failureOf(sent));
    const [invite_id, group_id] = [testId("InviteId", 3), testId("GroupId", 3)];
    const renewed = request(`POST ${W}/invites/{invite_id}/link`, {
      path: { workspace_id, invite_id },
    });
    expect(await words(renewed)).toContain("Make another one, which takes its place.");
    const body = { role: "member", label: "", lifetime: "week" } as const;
    const invite = request(`POST ${W}/invites`, { path: { workspace_id }, body });
    expect(await words(invite)).toContain("If it is in the list, revoke it there");
    const group = request(`PATCH ${W}/groups/{group_id}`, {
      path: { workspace_id, group_id },
      body: { name: "Cooks" },
    });
    const made = request("POST /api/workspaces", { body: { name: "A", slug: testSlug("a") } });
    for (const other of [group, made]) {
      expect(await words(other)).toMatch(/^This was done, but the answer got lost .* Look at/);
    }
  });

  it("answers with a public link and its address again where the server keeps it, and says that it is lost where not", async () => {
    const link_id = testId("PublicLinkId", 4);
    const address = `https://notes.example.org/shared/${"ef".repeat(32)}`;
    const made = { kind: "public_link", public_link_id: link_id } as const;
    const kept = aPublicLink({ id: link_id });
    let listed = [kept];
    const LINKS = `${W}/pages/{page_id}/public-links` as const;
    const api = mockApi({
      [`POST ${LINKS}`]: () => apiFailure("already_done", { made }),
      [`POST ${LINKS}/{link_id}/address`]: () => apiFailure("already_done"),
      [`GET ${LINKS}`]: () => ({ allowed: "yes", items: listed, next: null, above: [] }),
      [`POST ${LINKS}/{link_id}/address/read`]: () => ({ kind: "address", address }),
    });
    const path = { workspace_id, page_id };
    const body = { name: null, shows: "page", ends_at: null } as const;
    const make = () => request(`POST ${LINKS}`, { path, body });
    const renew = () => request(`POST ${LINKS}/{link_id}/address`, { path: { ...path, link_id } });
    expect(await make()).toEqual({ link: kept, address });
    expect(await renew()).toEqual({ link: kept, address });
    const READ = `POST ${LINKS}/{link_id}/address/read` as const;
    expect(api.calls(READ)[0]?.path).toEqual({ ...path, link_id });

    // A server without a secret key keeps none: it is not asked for one, and the address is lost.
    listed = [aPublicLink({ id: link_id, address: "shown_once" })];
    const words = async (sent: Promise<unknown>) => errorMessage(await failureOf(sent));
    expect(await words(make())).toContain(
      "The public link was made, but it got lost on the way to you, and it cannot be shown again.",
    );
    expect(await words(renew())).toContain("Make another one, which takes its place.");
    expect(api.calls(READ)).toHaveLength(2);

    // One that has ended since has nothing to say again.
    listed = [];
    expect(await words(renew())).toMatch(/^This was done, but the answer got lost/);
  });

  it.each([
    { kind: "token", token_id: testId("ApiTokenId", 8) },
    { kind: "invite", invite_id: testId("InviteId", 8) },
    { kind: "public_link", public_link_id: testId("PublicLinkId", 8) },
  ] as const)("never tells anybody to take back a $kind that may be in use", (made) => {
    const body = { code: "already_done", message: "done", field: null, made } as const;
    const error = new ApiError(409, "done", body);
    expect(errorMessage(new DoneBefore(error, "news"))).toMatch(/^This was done, .* Look at/);
    expect(errorMessage(new DoneBefore(error, "secret"))).toContain("Take it back");
  });

  it("answers with the thread or the comment that it made, out of the thread as it is now", async () => {
    const [thread_id, comment_id] = [testId("ThreadId", 2), testId("CommentId", 5)];
    const text: CommentBody = [{ type: "text", text: "Is the cabin booked?", marks: [] }];
    const comment = (id: CommentId): Comment => ({
      id,
      by: { kind: "gone" },
      said: { kind: "text", text, markdown: "Is the cabin booked?" },
      created_at: testTime("2026-12-25T15:00:00Z"),
      edited_at: null,
    });
    const [first, answer] = [comment(testId("CommentId", 4)), comment(comment_id)];
    const thread: Thread = {
      id: thread_id,
      page_id,
      anchor: { kind: "page" },
      status: { state: "open" },
      first,
      replies: 1,
      last: answer,
    };
    const T = `${W}/pages/{page_id}/threads`;
    const api = mockApi({
      [`POST ${T}`]: () => apiFailure("already_done", { made: { kind: "thread", thread_id } }),
      [`POST ${T}/{thread_id}/comments`]: () =>
        apiFailure("already_done", { made: { kind: "comment", comment_id } }),
      [`PUT ${T}/{thread_id}/state`]: () => apiFailure("already_done"),
      // The thread comes in two parts, and the comment that was made is in the second.
      [`GET ${T}/{thread_id}`]: ({ query }) => ({
        thread,
        items: query["after"] === first.id ? [answer] : [first],
        next: query["after"] === first.id ? null : first.id,
        named: { people: [], pages: [] },
      }),
    });
    const path = { workspace_id, page_id };
    const body = { text };
    const began = request(`POST ${T}`, { path, body });
    expect(await began).toEqual(thread);
    const said = request(`POST ${T}/{thread_id}/comments`, { path: { ...path, thread_id }, body });
    expect(await said).toEqual(answer);
    const resolved = request(`PUT ${T}/{thread_id}/state`, {
      path: { ...path, thread_id },
      body: { state: "resolved" },
    });
    expect(await resolved).toEqual(thread);
    expect(api.calls(`GET ${T}/{thread_id}`)).toHaveLength(4);
  });

  it("answers with how many notifications are unread now, after marking some as read", async () => {
    const N = `${W}/notifications`;
    const notification_id = testId("NotificationId", 3);
    const unread: Unread = { count: "exactly", unread: 2 };
    const api = mockApi({
      [`PUT ${N}/read`]: () => apiFailure("already_done"),
      [`PUT ${N}/{notification_id}/state`]: () => apiFailure("already_done"),
      [`GET ${N}/count`]: () => unread,
    });
    const through = { through: notification_id };
    const all = request(`PUT ${N}/read`, { path: { workspace_id }, body: through });
    expect(await all).toEqual(unread);
    const one = request(`PUT ${N}/{notification_id}/state`, {
      path: { workspace_id, notification_id },
      body: { state: "read" },
    });
    expect(await one).toEqual(unread);
    expect(api.calls(`GET ${N}/count`).map((call) => call.path)).toEqual([
      { workspace_id },
      { workspace_id },
    ]);
  });

  it("is an answer that never came when the server cannot say what is there now", async () => {
    mockApi({
      [`POST ${W}/pages`]: () => apiFailure("already_done", { made: { kind: "page", page_id } }),
      [`GET ${W}/pages/{page_id}`]: () => apiFailure("unavailable"),
    });
    const sent = request(`POST ${W}/pages`, { path: { workspace_id }, body: newPage });
    const failure = await failureOf(sent);
    expect(failure).toBeInstanceOf(AnswerLost);
    // Never "it was not made".
    expect(wasRefused(failure)).toBe(false);
    expect(unknownOutcome(failure)).toContain("We don't know if this went through.");
  });

  it("says that it is done where nobody can see the answer again, and is no refusal", async () => {
    const invite_id = testId("InviteId", 3);
    mockApi({
      [`POST ${W}/invites`]: () =>
        apiFailure("already_done", { made: { kind: "invite", invite_id } }),
    });
    const body = { role: "member", label: "", lifetime: "week" } as const;
    const failure = await failureOf(request(`POST ${W}/invites`, { path: { workspace_id }, body }));
    if (!(failure instanceof ApiError)) throw new Error("it was answered");
    expect(failure.body?.made).toEqual({ kind: "invite", invite_id });
    expect(wasRefused(failure)).toBe(false);
    expect(unknownOutcome(failure)).toBeNull();
    expect(errorMessage(failure)).toMatch(
      /^The invite was made .* Take it back and make another\.$/,
    );
  });
});
