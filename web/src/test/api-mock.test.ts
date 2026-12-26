import { afterEach, describe, expect, it } from "vitest";

import { ApiError, errorBehaviour } from "../api/errors";
import { request } from "../api/request";
import { apiFailure, errorStatuses, mockApi, takeUnmockedCalls } from "./api-mock";
import { testId } from "./ids";
import { aWorkspace } from "./people";

const id = testId("WorkspaceId", 7);
const get = () => request("GET /api/workspaces/{workspace_id}", { path: { workspace_id: id } });

describe("mockApi", () => {
  it("answers a route with what its handler returns", async () => {
    const family = aWorkspace({ id, name: "Family" });
    const api = mockApi({
      "GET /api/workspaces/{workspace_id}": () => family,
      "POST /api/auth/logout": () => null,
    });

    expect(await get()).toEqual(family);
    expect(await request("POST /api/auth/logout", {})).toBeNull();
    expect(api.calls("GET /api/workspaces/{workspace_id}")).toEqual([
      { path: { workspace_id: id }, query: {}, body: null },
    ]);
    expect(api.calls("GET /api/session")).toEqual([]);
  });

  it("tells the handler what was asked", async () => {
    mockApi({
      "GET /api/workspaces/{workspace_id}": ({ path }) => aWorkspace({ id: path.workspace_id }),
    });
    expect((await get()).id).toBe(id);
  });

  it("answers with a failure as the server would", async () => {
    mockApi({ "GET /api/session": () => apiFailure("rate_limited", { retryAfter: 30 }) });
    const error: unknown = await request("GET /api/session", {}).catch((e: unknown) => e);
    expect(error).toBeInstanceOf(ApiError);
    expect(error).toMatchObject({ status: 429, code: "rate_limited", retryAfter: 30 });
  });

  it("sends each code with the status that the server documents", () => {
    expect([...errorStatuses.keys()].sort()).toEqual(Object.keys(errorBehaviour).sort());
    expect(apiFailure("link_invalid").toResponse().status).toBe(410);
  });

  it("can change its answers while the test runs", async () => {
    const api = mockApi({ "GET /api/session": () => ({ state: "anonymous" }) });
    api.mock({ "GET /api/session": () => ({ state: "setup_required" }) });
    expect(await request("GET /api/session", {})).toEqual({ state: "setup_required" });
  });
});

describe("a call that no handler expects", () => {
  // What setup.ts does after every test: the code under test may swallow the rejected request.
  afterEach(() => {
    expect(takeUnmockedCalls()).toEqual([]);
  });

  it("is refused, and remembered so that the test fails", async () => {
    mockApi({});
    await expect(request("GET /api/session", {})).rejects.toThrow("GET /api/session");
    expect(takeUnmockedCalls()).toEqual(["GET /api/session"]);
  });
});
