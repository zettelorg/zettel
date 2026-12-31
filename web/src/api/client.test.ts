import { afterEach, beforeEach, describe, expect, expectTypeOf, it, vi } from "vitest";

import { PATIENCE } from "@/lib/patience";

import { createRequest, KEPT_ALIVE_BYTES, KEPT_ALIVE_REQUESTS } from "./client";
import { ApiError, NoAnswer } from "./errors";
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
    const info: Info = {
      name: "zettel",
      version: "1.2.3",
      ui: null,
      link_previews: "on",
      embeds: "on",
    };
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

  it("names each change, and nothing that only reads", async () => {
    const fetchMock = answer(new Response(null, { status: 204 }));
    const drop = () => request("DELETE /api/things/{thing_id}", { path: { thing_id: "1" } });
    await drop();
    await drop();
    await request("DELETE /api/things/{thing_id}", { path: { thing_id: "1" } }, undefined, {
      endsWithPage: true,
    });
    const keys = fetchMock.mock.calls.map(([, init]) =>
      new Headers(init.headers).get("Change-Key"),
    );
    expect(keys).toHaveLength(3);
    for (const key of keys) {
      expect(key).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/);
    }
    // Twice the same click is two changes.
    expect(new Set(keys).size).toBe(3);

    const read = answer(Response.json({}));
    await request("GET /api/info", {});
    expect(new Headers(read.mock.calls[0]?.[1].headers).has("Change-Key")).toBe(false);
  });

  it("gives null for a 204", async () => {
    answer(new Response(null, { status: 204 }));
    const got = await request("DELETE /api/things/{thing_id}", { path: { thing_id: "1" } });
    expect(got).toBeNull();
    expectTypeOf(got).toEqualTypeOf<null>();
  });

  it("can be cancelled by whoever asked", () => {
    const fetchMock = vi.fn(
      (_url: string, _init: RequestInit) => new Promise<Response>(() => undefined),
    );
    vi.stubGlobal("fetch", fetchMock);
    const stop = new AbortController();
    void request("GET /api/info", {}, stop.signal).catch(() => undefined);
    expect(fetchMock.mock.calls[0]?.[1].signal?.aborted).toBe(false);
    stop.abort();
    expect(fetchMock.mock.calls[0]?.[1].signal?.aborted).toBe(true);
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

  it("is not kept alive when it has to end with its page", async () => {
    const { open, kept } = held();
    const sent = request("DELETE /api/things/{thing_id}", { path: { thing_id: "1" } }, undefined, {
      endsWithPage: true,
    });
    expect(kept()).toEqual([false]);
    open[0]?.(new Response(null, { status: 204 }));
    await sent;
  });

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
      made: null,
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

  it("reads what a change has made, and nothing that this build does not know", async () => {
    const page_id = "0190b2f0-7c3a-7e4b-9a51-0242ac120002";
    for (const [made, read] of [
      [
        { kind: "page", page_id },
        { kind: "page", page_id },
      ],
      [{ kind: "page", page_id: "../../admin" }, null],
      [{ kind: "page" }, null],
      [{ kind: "copy", page_id }, null],
      [{ kind: "robot", robot_id: page_id }, null],
      ["page", null],
      [null, null],
      // From a server that is older than this page.
      [undefined, null],
    ]) {
      const body = { code: "already_done", message: "it is done", field: null, made };
      const error = await failure(Response.json(body, { status: 409 }));
      expect(error.body?.made).toEqual(read);
    }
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

describe("a server that says nothing", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  /** A server that never answers. `taken()` says whether the request was taken back from it. */
  function silent() {
    const fetchMock = vi.fn(
      (_url: string, _init: RequestInit) => new Promise<Response>(() => undefined),
    );
    vi.stubGlobal("fetch", fetchMock);
    return { taken: () => fetchMock.mock.calls.map(([, init]) => init.signal?.aborted) };
  }

  /** A server whose answer comes in pieces, when the test says so. */
  function slow() {
    let controller: ReadableStreamDefaultController<Uint8Array> | null = null;
    const body = new ReadableStream<Uint8Array>({
      start(given) {
        controller = given;
      },
    });
    vi.stubGlobal(
      "fetch",
      vi.fn(() => Promise.resolve(new Response(body))),
    );
    const encoder = new TextEncoder();
    return {
      send: (text: string) => controller?.enqueue(encoder.encode(text)),
      end: () => controller?.close(),
    };
  }

  it.each(["GET /api/info", "DELETE /api/things/{thing_id}"] as const)(
    "gives %s up after a while, and takes the request back so that its connection is free",
    async (route) => {
      const { taken } = silent();
      const asked =
        route === "GET /api/info"
          ? request(route, {})
          : request(route, { path: { thing_id: "1" } });
      const failed = expect(asked).rejects.toBeInstanceOf(NoAnswer);
      await vi.advanceTimersByTimeAsync(PATIENCE - 1);
      expect(taken()).toEqual([false]);
      await vi.advanceTimersByTimeAsync(1);
      await failed;
      expect(taken()).toEqual([true]);
    },
  );

  it("measures from the last piece of an answer, so a long one on a slow line is read to its end", async () => {
    const server = slow();
    const asked = request("GET /api/info", {});
    for (const piece of ['{"version":', '"1.2.3",', '"name":', '"zettel"', "}"]) {
      await vi.advanceTimersByTimeAsync(PATIENCE - 1);
      server.send(piece);
    }
    await vi.advanceTimersByTimeAsync(PATIENCE - 1);
    server.end();
    await expect(asked).resolves.toEqual({ name: "zettel", version: "1.2.3" });
  });

  it("gives an answer up that stops half way", async () => {
    const server = slow();
    const failed = expect(request("GET /api/info", {})).rejects.toBeInstanceOf(NoAnswer);
    await vi.advanceTimersByTimeAsync(PATIENCE - 1);
    server.send('{"version":');
    await vi.advanceTimersByTimeAsync(PATIENCE);
    await failed;
  });

  it("leaves no clock running once it is answered", async () => {
    answer(Response.json({ name: "zettel", version: "1" }));
    await request("GET /api/info", {});
    expect(vi.getTimerCount()).toBe(0);
  });
});
