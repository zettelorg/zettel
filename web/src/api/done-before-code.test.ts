import { expect, it, vi } from "vitest";

import { apiFailure, mockApi } from "@/test/api-mock";
import { testId } from "@/test/ids";

import { ApiError, errorMessage } from "./errors";
import { unknownOutcome, wasRefused } from "./outcome";
import { request } from "./request";

// What answers a change again is code that is fetched when a server first says "done before". Here
// it does not arrive, as when the network that lost the first answer is still not back, or when the
// server was upgraded in the meantime and no longer has the code of the page that is open.
vi.mock("./done-before", () => {
  throw new Error("the code did not arrive");
});

const W = "/api/workspaces/{workspace_id}";
const workspace_id = testId("WorkspaceId", 1);

it("keeps what the server said when the code that asks again does not arrive", async () => {
  const page_id = testId("PageId", 7);
  const api = mockApi({
    [`POST ${W}/pages`]: () => apiFailure("already_done", { made: { kind: "page", page_id } }),
  });
  const body = {
    parent: { in: "space", space_id: testId("SpaceId", 1) },
    order: { to: "last" },
    title: "Soup",
    icon: null,
  } as const;
  const sent = request(`POST ${W}/pages`, { path: { workspace_id }, body });
  const failure: unknown = await sent.catch((error: unknown) => error);
  if (!(failure instanceof ApiError)) throw new Error("it was answered");
  // That it is done, and what was made: never "it was not made", and never "nobody knows".
  expect(failure.code).toBe("already_done");
  expect(failure.body?.made).toEqual({ kind: "page", page_id });
  expect(wasRefused(failure)).toBe(false);
  expect(unknownOutcome(failure)).toBeNull();
  // The change is not sent again.
  expect(api.calls(`POST ${W}/pages`)).toHaveLength(1);
});

it("still says which secret to take back, so that a second one is not made beside it", async () => {
  const invite_id = testId("InviteId", 3);
  mockApi({
    [`POST ${W}/invites`]: () =>
      apiFailure("already_done", { made: { kind: "invite", invite_id } }),
  });
  const body = { role: "member", label: "", lifetime: "week" } as const;
  const sent = request(`POST ${W}/invites`, { path: { workspace_id }, body });
  const failure: unknown = await sent.catch((error: unknown) => error);
  if (!(failure instanceof ApiError)) throw new Error("it was answered");
  expect(failure.body?.made).toEqual({ kind: "invite", invite_id });
  expect(wasRefused(failure)).toBe(false);
  expect(errorMessage(failure)).toMatch(/^The invite was made .* Take it back and make another\.$/);
});
