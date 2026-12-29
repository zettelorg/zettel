import { expect, it, vi } from "vitest";

import { apiFailure, mockApi } from "@/test/api-mock";
import { testId } from "@/test/ids";

import { AnswerLost, unknownOutcome, wasRefused } from "./outcome";
import { request } from "./request";

// What answers a change again is code that is fetched when a server first says "done before". Here
// it does not arrive, as when the network that lost the first answer is still not back.
vi.mock("./done-before", () => {
  throw new Error("the code did not arrive");
});

const W = "/api/workspaces/{workspace_id}";

it("is an answer that never came when the code that asks again does not arrive", async () => {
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
  const sent = request(`POST ${W}/pages`, {
    path: { workspace_id: testId("WorkspaceId", 1) },
    body,
  });
  const failure: unknown = await sent.catch((error: unknown) => error);
  expect(failure).toBeInstanceOf(AnswerLost);
  // Never "it was not made", and the change is not sent again.
  expect(wasRefused(failure)).toBe(false);
  expect(unknownOutcome(failure)).toContain("We don't know if this went through.");
  expect(api.calls(`POST ${W}/pages`)).toHaveLength(1);
});
