import { describe, expect, expectTypeOf, it } from "vitest";

import type { RouteKey } from "./request";
import { routeUrl, type JsonRoutes } from "./route";

describe("routeUrl", () => {
  it("splits the route into its method and path", () => {
    expect(routeUrl("GET /api/session", {})).toEqual({
      method: "GET",
      path: "/api/session",
      url: "/api/session",
    });
  });

  it("percent-encodes path parameters", () => {
    const { url } = routeUrl("PUT /api/groups/{group_id}/members/{user_id}", {
      path: { group_id: "a/b?c#d", user_id: "é &" },
    });
    expect(url).toBe("/api/groups/a%2Fb%3Fc%23d/members/%C3%A9%20%26");
  });

  it("refuses a path parameter that is missing or would climb out of the path", () => {
    const route = "GET /api/pages/{page_id}";
    expect(() => routeUrl(route, { path: {} })).toThrow("page_id");
    expect(() => routeUrl(route, { path: { page_id: "" } })).toThrow("page_id");
    expect(() => routeUrl(route, { path: { page_id: ".." } })).toThrow("page_id");
  });

  it("leaves out null query values and encodes the others", () => {
    const { path, url } = routeUrl("GET /api/audit", {
      query: { before: null, after: "a&b", limit: 5 },
    });
    expect(url).toBe("/api/audit?after=a%26b&limit=5");
    expect(path).toBe("/api/audit");
    expect(routeUrl("GET /api/audit", { query: { before: null } }).url).toBe("/api/audit");
  });

  it("joins an array with commas", () => {
    const { url } = routeUrl("GET /api/pages", { query: { ids: ["a", "b,c", "d"] } });
    expect(url).toBe("/api/pages?ids=a,b%2Cc,d");
  });
});

describe("JsonRoutes", () => {
  interface Json {
    path: null;
    query: null;
    body: { title: string };
    response: string[];
  }
  interface Upload extends Omit<Json, "body"> {
    body: Blob;
  }
  interface Download extends Omit<Json, "response"> {
    response: Blob;
  }

  it("leaves out what `fetch` with JSON cannot send or read", () => {
    expectTypeOf<
      JsonRoutes<{ "PUT /a": Json; "POST /b": Upload; "GET /c": Download }>
    >().toEqualTypeOf<{ "PUT /a": Json }>();
    type Files = Extract<RouteKey, `${string} ${string}/files${string}`>;
    expectTypeOf<Files>().toEqualTypeOf<
      | "GET /api/workspaces/{workspace_id}/pages/{page_id}/files"
      | "POST /api/workspaces/{workspace_id}/pages/{page_id}/files/copy"
      | "POST /api/workspaces/{workspace_id}/pages/{page_id}/files/fetch"
    >();
  });
});
