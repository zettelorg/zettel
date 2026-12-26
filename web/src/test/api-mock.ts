import { vi } from "vitest";

import type { errorBehaviour } from "../api/errors";
import type { ApiRoutes } from "../api/pending";
import type { RouteKey } from "../api/request";
import type { ApiErrorBody } from "../api/types";

type ErrorCode = keyof typeof errorBehaviour;

/** The status the server sends each code with. */
const statuses = {
  bad_request: 400,
  unauthenticated: 401,
  invalid_credentials: 401,
  forbidden: 403,
  cross_origin: 403,
  not_found: 404,
  conflict: 409,
  email_taken: 409,
  slug_taken: 409,
  last_owner: 409,
  last_admin: 409,
  last_full_access: 409,
  inherited_access_is_wider: 409,
  access_would_change: 409,
  page_trashed: 409,
  parent_trashed: 409,
  link_invalid: 410,
  payload_too_large: 413,
  rate_limited: 429,
  internal: 500,
  unavailable: 503,
} as const satisfies Record<ErrorCode, number>;

interface FailureOptions {
  message?: string;
  /** The part of the request that has to change. */
  field?: string;
  /** Seconds, sent as `Retry-After`. */
  retryAfter?: number;
}

class MockFailure {
  readonly code: ErrorCode;
  readonly options: FailureOptions;

  constructor(code: ErrorCode, options: FailureOptions) {
    this.code = code;
    this.options = options;
  }

  toResponse(): Response {
    const { message = `mocked ${this.code}`, field = null, retryAfter } = this.options;
    const headers = new Headers();
    if (retryAfter !== undefined) headers.set("Retry-After", String(retryAfter));
    const body: ApiErrorBody = { code: this.code, message, field };
    return Response.json(body, { status: statuses[this.code], headers });
  }
}

/** What a handler returns to fail: `() => apiFailure("slug_taken")`. */
export function apiFailure(code: ErrorCode, options: FailureOptions = {}): MockFailure {
  return new MockFailure(code, options);
}

/** One request as the server saw it. `query` holds the text of each value that was sent. */
export interface MockCall<Path = object | null, Body = object | null> {
  path: Path;
  query: Record<string, string>;
  body: Body;
}

type Answer<Route extends RouteKey> = ApiRoutes[Route]["response"] | MockFailure;

export type MockHandlers = {
  [Route in RouteKey]?: (
    call: MockCall<ApiRoutes[Route]["path"], ApiRoutes[Route]["body"]>,
  ) => Answer<Route> | Promise<Answer<Route>>;
};

interface MockedRoute {
  pattern: RegExp;
  // A method, so that a handler for one route's input fits the type of all of them.
  handle(call: MockCall): unknown;
  calls: MockCall[];
}

const unmocked: string[] = [];

/** The requests no handler expected since the last time this was asked. */
export function takeUnmockedCalls(): string[] {
  return unmocked.splice(0);
}

function toPattern(route: string): RegExp {
  return new RegExp(`^${route.replace(/\{(\w+)\}/g, "(?<$1>[^/]+)")}$`);
}

function readCall(groups: Record<string, string> | undefined, url: URL, body: unknown): MockCall {
  const values = Object.entries(groups ?? {}).map(
    ([name, text]) => [name, decodeURIComponent(text)] as const,
  );
  const json: unknown = typeof body === "string" ? JSON.parse(body) : null;
  return {
    path: values.length === 0 ? null : Object.fromEntries<string>(values),
    query: Object.fromEntries(url.searchParams),
    body: typeof json === "object" ? json : null,
  };
}

function toResponse(answer: unknown): Response {
  if (answer instanceof MockFailure) return answer.toResponse();
  return answer === null ? new Response(null, { status: 204 }) : Response.json(answer);
}

/**
 * Plays the server for this test:
 *
 *     const api = mockApi({ "GET /api/session": () => signedIn() });
 *     …
 *     expect(api.calls("POST /api/auth/logout")).toHaveLength(1);
 *
 * Handlers and their answers have the types of the real routes. A request without a handler is
 * refused, and fails the test. `api.mock` adds handlers or replaces them.
 */
export function mockApi(handlers: MockHandlers) {
  const routes = new Map<string, MockedRoute>();

  const mock = (more: MockHandlers) => {
    for (const [route, handle] of Object.entries(more)) {
      routes.set(route, { calls: [], ...routes.get(route), pattern: toPattern(route), handle });
    }
  };

  const answer = async (address: string, init: RequestInit = {}): Promise<Response> => {
    const url = new URL(address, window.location.href);
    const asked = `${init.method ?? "GET"} ${url.pathname}`;
    for (const mocked of routes.values()) {
      const match = mocked.pattern.exec(asked);
      if (match === null) continue;
      const call = readCall(match.groups, url, init.body);
      mocked.calls.push(call);
      return toResponse(await mocked.handle(call));
    }
    unmocked.push(asked);
    throw new Error(`no mock for ${asked}`);
  };

  mock(handlers);
  vi.stubGlobal("fetch", vi.fn(answer));
  return { mock, calls: (route: RouteKey): MockCall[] => routes.get(route)?.calls ?? [] };
}
