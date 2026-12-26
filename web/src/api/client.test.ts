import { afterEach, describe, expect, it, vi } from "vitest";

import { ApiError, getJson } from "./client";
import type { GetPath } from "./routes";
import type { ApiErrorBody } from "./types";

function respondWith(response: Response) {
  vi.stubGlobal(
    "fetch",
    vi.fn(() => Promise.resolve(response)),
  );
}

async function failure(path: GetPath): Promise<ApiError> {
  const error: unknown = await getJson(path).catch((e: unknown) => e);
  if (!(error instanceof ApiError)) throw new Error(`expected ApiError, got ${String(error)}`);
  return error;
}

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("getJson", () => {
  it("keeps the caller's headers and asks for JSON", async () => {
    const fetchMock = vi.fn((_input: string, _init: RequestInit) =>
      Promise.resolve(Response.json({ status: "ok" })),
    );
    vi.stubGlobal("fetch", fetchMock);

    await getJson("/api/health", { headers: new Headers({ "X-Trace": "1" }) });

    const headers = new Headers(fetchMock.mock.calls[0]?.[1].headers);
    expect(headers.get("X-Trace")).toBe("1");
    expect(headers.get("Accept")).toBe("application/json");
  });
});

describe("getJson errors", () => {
  it("parses a typed ApiErrorBody", async () => {
    const body: ApiErrorBody = {
      code: "not_found",
      message: "no such API route: /api/info",
      field: null,
    };
    respondWith(Response.json(body, { status: 404 }));

    const error = await failure("/api/info");
    expect(error.status).toBe(404);
    expect(error.body).toEqual(body);
    expect(error.code).toBe("not_found");
    expect(error.message).toBe("GET /api/info failed: 404 not_found: no such API route: /api/info");
  });

  it("tolerates a non-JSON body", async () => {
    respondWith(
      new Response("<html>bad gateway</html>", { status: 502, statusText: "Bad Gateway" }),
    );

    const error = await failure("/api/info");
    expect(error.status).toBe(502);
    expect(error.body).toBeNull();
    expect(error.code).toBeNull();
    expect(error.message).toBe("GET /api/info failed: 502 Bad Gateway");
  });

  it("does not trust JSON that is not an ApiErrorBody", async () => {
    respondWith(
      Response.json({ code: "teapot", message: "short and stout", field: null }, { status: 418 }),
    );

    const error = await failure("/api/info");
    expect(error.body).toBeNull();
    expect(error.code).toBeNull();
  });
});
