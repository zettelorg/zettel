import { describe, expect, it } from "vitest";

import { apiFailure, mockApi } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { aNode } from "@/test/pages";
import { aPerson, signedIn } from "@/test/people";
import { aPage } from "@/test/workspace";

import { ApiError, errorMessage } from "./errors";
import { AnswerLost, unknownOutcome, wasRefused } from "./outcome";
import { request } from "./request";

const W = "/api/workspaces/{workspace_id}";
const workspace_id = testId("WorkspaceId", 1);
const page_id = testId("PageId", 7);

const failureOf = (sent: Promise<unknown>) => sent.catch((error: unknown) => error);
const page = aPage(aNode(7));

const newPage = {
  parent: { in: "space", space_id: testId("SpaceId", 1) },
  order: { to: "last" },
  title: "Soup",
  icon: null,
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
    const body = { edit: "clear_icon" } as const;
    expect(await request(`PATCH ${W}/pages/{page_id}`, { path, body })).toEqual(page);
    expect(await request("PATCH /api/me", { body: { display_name: "Ana" } })).toEqual(aPerson());
  });

  it("answers with nothing where the answer has nothing in it", async () => {
    mockApi({ [`DELETE ${W}/pages/{page_id}`]: () => apiFailure("already_done") });
    const path = { workspace_id, page_id };
    expect(await request(`DELETE ${W}/pages/{page_id}`, { path })).toBeNull();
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
