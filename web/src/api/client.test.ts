import { describe, expect, expectTypeOf, it, vi } from "vitest";

import { createRequest, KEPT_ALIVE_BYTES, KEPT_ALIVE_REQUESTS } from "./client";
import { ApiError } from "./errors";
import type { ApiErrorBody, Health, Info } from "./types";

/** A route table of this test's own, with one route per kind of input and answer. */
interface Rename {
  name: string;
}
interface Routes {
  "GET /api/info": { path: null; query: null; body: null; response: Info };
  "GET /api/things": {
    path: null;
    query: { ids: string[]; after: string | null };
    body: null;
    response: Health[];
  };
  "PATCH /api/things/{thing_id}": {
    path: { thing_id: string };
    query: null;
    body: Rename;
    response: Info;
  };
  "DELETE /api/things/{thing_id}": {
    path: { thing_id: string };
    query: null;
    body: null;
    response: null;
  };
}

const request = createRequest<Routes>();

function answer(response: Response) {
  const fetchMock = vi.fn((_url: string, _init: RequestInit) => Promise.resolve(response));
  vi.stubGlobal("fetch", fetchMock);
  return fetchMock;
}

async function failure(response: Response): Promise<ApiError> {
  answer(response);
  const error: unknown = await request("GET /api/info", {}).catch((e: unknown) => e);
  if (!(error instanceof ApiError)) throw new Error(`expected ApiError, got ${String(error)}`);
  return error;
}

describe("request", () => {
  it("asks for JSON and answers with the route's own type", async () => {
    const info: Info = { name: "zettel", version: "1.2.3" };
    const fetchMock = answer(Response.json(info));

    const got = await request("GET /api/info", {});

    expect(got).toEqual(info);
    expectTypeOf(got).toEqualTypeOf<Info>();
    const [url, init] = fetchMock.mock.calls[0] ?? [];
    expect(url).toBe("/api/info");
    expect(init?.method).toBe("GET");
    expect(init?.body).toBeUndefined();
    const headers = new Headers(init?.headers);
    expect(headers.get("Accept")).toBe("application/json");
    expect(headers.has("Content-Type")).toBe(false);
  });

  it("puts the parts of the input where they belong", async () => {
    const fetchMock = answer(Response.json({}));

    await request("PATCH /api/things/{thing_id}", {
      path: { thing_id: "a b" },
      body: { name: "x" },
    });
    await request("GET /api/things", { query: { ids: ["1", "2"], after: null } }).catch(() => null);

    const [url, init] = fetchMock.mock.calls[0] ?? [];
    expect(url).toBe("/api/things/a%20b");
    expect(init?.method).toBe("PATCH");
    expect(init?.body).toBe('{"name":"x"}');
    expect(new Headers(init?.headers).get("Content-Type")).toBe("application/json");
    expect(fetchMock.mock.calls[1]?.[0]).toBe("/api/things?ids=1,2");
  });

  it("gives null for a 204", async () => {
    answer(new Response(null, { status: 204 }));
    const got = await request("DELETE /api/things/{thing_id}", { path: { thing_id: "1" } });
    expect(got).toBeNull();
    expectTypeOf(got).toEqualTypeOf<null>();
  });

  it("says when it hears from the server, for whoever measures how long that is ago", async () => {
    const encoder = new TextEncoder();
    const body = new ReadableStream<Uint8Array>({
      start(controller) {
        controller.enqueue(encoder.encode('{"version":'));
        controller.enqueue(encoder.encode('"1.2.3",'));
        controller.enqueue(encoder.encode('"name":"zettel"}'));
        controller.close();
      },
    });
    vi.stubGlobal(
      "fetch",
      vi.fn(() => Promise.resolve(new Response(body))),
    );
    const alive = vi.fn();
    const info = await request("GET /api/info", {}, undefined, alive);
    expect(info).toMatchObject({ version: "1.2.3" });
    // Once for the answer's head, and once for each piece of its body.
    expect(alive.mock.calls.length).toBeGreaterThanOrEqual(4);
  });

  it("can be cancelled", async () => {
    const fetchMock = answer(Response.json({}));
    const { signal } = new AbortController();
    await request("GET /api/info", {}, signal);
    expect(fetchMock.mock.calls[0]?.[1].signal).toBe(signal);
  });
});

describe("a write that outlives its page", () => {
  /** A server that answers each request when the test says so. */
  function held() {
    const open: ((response: Response) => void)[] = [];
    const fetchMock = vi.fn(
      (_url: string, _init: RequestInit) =>
        new Promise<Response>((resolve) => {
          open.push(resolve);
        }),
    );
    vi.stubGlobal("fetch", fetchMock);
    const kept = () => fetchMock.mock.calls.map(([, init]) => init.keepalive === true);
    return { open, kept };
  }
  const rename = (name: string) =>
    request("PATCH /api/things/{thing_id}", { path: { thing_id: "1" }, body: { name } });

  it("is kept alive by the browser when the page goes, and a read is not", async () => {
    const { open, kept } = held();
    const all = [
      rename("x"),
      request("DELETE /api/things/{thing_id}", { path: { thing_id: "1" } }),
      request("GET /api/info", {}),
    ];
    for (const give of open) give(Response.json({}));
    await Promise.all(all);
    expect(kept()).toEqual([true, true, false]);
  });

  it("goes out as an ordinary request when it is larger than a browser keeps alive", async () => {
    const { open, kept } = held();
    const both = [rename("x".repeat(KEPT_ALIVE_BYTES)), rename("small")];
    expect(kept()).toEqual([false, true]);
    for (const give of open) give(Response.json({}));
    await Promise.all(both);
  });

  it("counts what is on its way together, in bytes, and counts it no longer once it is answered", async () => {
    const { open, kept } = held();
    // Two bytes a letter: half the room in characters fills it.
    const half = "é".repeat(KEPT_ALIVE_BYTES / 4);
    const first = rename(half);
    void rename(half);
    expect(kept()).toEqual([true, false]);
    open[0]?.(Response.json({}));
    await first;
    const third = rename(half);
    expect(kept()).toEqual([true, false, true]);
    // One that failed is over too.
    open[2]?.(Response.json({}, { status: 500 }));
    await third.catch(() => null);
    const last = rename(half);
    expect(kept()).toEqual([true, false, true, true]);
    for (const give of open) give(Response.json({}));
    await last;
  });
});

describe("writes that outlive their page, counted", () => {
  it("are kept alive only as many at a time as a browser takes, and again once one is answered", async () => {
    const open: ((response: Response) => void)[] = [];
    const fetchMock = vi.fn(
      (_url: string, _init: RequestInit) =>
        new Promise<Response>((resolve) => {
          open.push(resolve);
        }),
    );
    vi.stubGlobal("fetch", fetchMock);
    const rename = () =>
      request("PATCH /api/things/{thing_id}", { path: { thing_id: "1" }, body: { name: "x" } });
    const all = Array.from({ length: KEPT_ALIVE_REQUESTS + 2 }, rename);
    const kept = () => fetchMock.mock.calls.map(([, init]) => init.keepalive === true);
    expect(kept().filter(Boolean)).toHaveLength(KEPT_ALIVE_REQUESTS);
    expect(kept().slice(-2)).toEqual([false, false]);

    open[0]?.(Response.json({}));
    await all[0];
    const next = rename();
    expect(kept().at(-1)).toBe(true);
    for (const give of open) give(Response.json({}));
    await Promise.all([...all, next]);
  });
});

describe("request errors", () => {
  it("parses a typed ApiErrorBody", async () => {
    const body: ApiErrorBody = {
      code: "not_found",
      message: "no such API route: /api/info",
      field: null,
    };
    const error = await failure(Response.json(body, { status: 404 }));
    expect(error.status).toBe(404);
    expect(error.body).toEqual(body);
    expect(error.code).toBe("not_found");
    expect(error.message).toBe("GET /api/info failed: 404 not_found: no such API route: /api/info");
  });

  it("names the path that was asked for, without its query", async () => {
    answer(Response.json({}, { status: 500, statusText: "Oops" }));
    await expect(
      request("GET /api/things", { query: { ids: ["1"], after: "secret" } }),
    ).rejects.toThrow(/^GET \/api\/things failed: 500 Oops$/);
  });

  it("tolerates a non-JSON body", async () => {
    const error = await failure(
      new Response("<html>bad gateway</html>", { status: 502, statusText: "Bad Gateway" }),
    );
    expect(error.status).toBe(502);
    expect(error.body).toBeNull();
    expect(error.code).toBeNull();
    expect(error.message).toBe("GET /api/info failed: 502 Bad Gateway");
  });

  it("does not trust JSON that is not an ApiErrorBody", async () => {
    const error = await failure(
      Response.json({ code: "teapot", message: "short and stout", field: null }, { status: 418 }),
    );
    expect(error.body).toBeNull();
    expect(error.code).toBeNull();
  });

  it.each([
    ["30", 30],
    ["0", 0],
    [null, null],
    ["Fri, 25 Dec 2026 10:00:00 GMT", null],
    ["-1", null],
  ])("reads Retry-After %j as %j seconds", async (header, seconds) => {
    const headers = new Headers(header === null ? {} : { "Retry-After": header });
    const error = await failure(new Response("", { status: 429, headers }));
    expect(error.retryAfter).toBe(seconds);
  });
});
