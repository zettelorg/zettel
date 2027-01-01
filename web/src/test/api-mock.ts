import { expect } from "vitest";

import type { RouteKey } from "../api/request";
import type { ApiErrorBody, ApiErrorCode, ApiRoutes, Made } from "../api/types";
import { errorStatuses } from "./error-statuses";
import { listOf } from "./lists";
import { passwordOnly } from "./sign-in";

interface FailureOptions {
  message?: string;
  /** The part of the request that has to change. */
  field?: string;
  /** What the change made that was done before. */
  made?: Made;
  /** Seconds, sent as `Retry-After`. */
  retryAfter?: number;
}

class MockFailure {
  readonly code: ApiErrorCode;
  readonly options: FailureOptions;

  constructor(code: ApiErrorCode, options: FailureOptions) {
    this.code = code;
    this.options = options;
  }

  toResponse(): Response {
    const { message = `mocked ${this.code}`, field = null, made = null, retryAfter } = this.options;
    const headers = new Headers();
    if (retryAfter !== undefined) headers.set("Retry-After", String(retryAfter));
    const body: ApiErrorBody = { code: this.code, message, field, made };
    return Response.json(body, { status: errorStatuses[this.code], headers });
  }
}

/** What a handler returns to fail: `() => apiFailure("slug_taken")`. */
export function apiFailure(code: ApiErrorCode, options: FailureOptions = {}): MockFailure {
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

/** The routes that the test which runs now answers. None until it calls `mockApi`. */
type Server = Map<string, MockedRoute>;

/**
 * Whose requests these are. While a test runs, they are its own: answered by its handlers, or
 * refused and held against it. Once it has ended, nothing is answered any more, so that whatever
 * its code still asks comes to an end there and never reaches the server of the next test.
 */
let server: Server | null = null;
/** How many requests were made at all, for telling when none is made any more. */
let asked = 0;
/** How many of them have ended, with an answer or without one. */
let answered = 0;
/** Lets go of every request that is waiting for a handler's answer. */
const waiting = new Set<() => void>();

const unmocked: string[] = [];

/** The requests no handler expected since the last time this was asked, each with its test. */
export function takeUnmockedCalls(): string[] {
  return unmocked.splice(0);
}

/** Said to code that asks after its test has ended. Nothing shows it, and no test fails by it. */
class TestEnded extends Error {
  constructor(request: string) {
    super(`${request} was asked after its test had ended`);
    this.name = "TestEnded";
  }
}

/**
 * A handler's answer, or a refusal as soon as the test ends, whichever comes first. It costs an
 * answer one turn of the promise queue and no more: tests count those turns.
 */
function untilTheTestEnds<Answer>(answer: Answer | Promise<Answer>, request: string) {
  return new Promise<Answer>((resolve, reject) => {
    const letGo = () => {
      reject(new TestEnded(request));
    };
    waiting.add(letGo);
    Promise.resolve(answer).then(
      (value) => {
        waiting.delete(letGo);
        resolve(value);
      },
      (error: unknown) => {
        waiting.delete(letGo);
        reject(error instanceof Error ? error : new Error(String(error)));
      },
    );
  });
}

/** A test begins: requests are its own from now on. Called by `setup.ts`. */
export function startServer(): void {
  server = new Map();
}

/**
 * The test has ended. Requests that wait for an answer are let go, and whatever is asked from now
 * on is refused at once. Called by `setup.ts`, before anything else is taken down.
 */
export function stopServer(): void {
  server = null;
  for (const letGo of [...waiting]) letGo();
}

/** How many requests were made so far, answered or not. */
export function requestsSoFar(): number {
  return asked;
}

/** How many of them have their answer, or were refused. */
export function answersSoFar(): number {
  return answered;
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

const WORKSPACE = "/api/workspaces/{workspace_id}";
const PAGE = `${WORKSPACE}/pages/{page_id}`;

/**
 * What a test need not say. A browser that belongs to nobody asks for the ways to sign in next to
 * the question of who is signed in, whatever the test is about, and a server without a provider
 * is what most tests mean. So is a workspace without tags and a page that nothing links to: every
 * open page asks for its tags and its properties, for those it could get, for the pages that link to it, and for the
 * threads of comments on it, of which most pages in a test have none. The share dialog of a page
 * asks for its public links, which most pages do not have. Every workspace shows how much its reader has not read, which is
 * nothing, and an open page asks who could be mentioned on it, which is nobody. A page that is open for writing also
 * asks what the server shows of links, which is everything. Whoever opens the search asks where the text of the pages
 * goes for it, which is nowhere. A handler of the test's own replaces
 * it.
 */
const byDefault: MockHandlers = {
  "GET /api/auth/methods": passwordOnly,
  "GET /api/info": () => ({
    name: "zettel",
    version: "0.0.0",
    ui: null,
    link_previews: "on",
    embeds: "on",
  }),
  [`GET ${WORKSPACE}/tags`]: () => listOf([]),
  [`GET ${PAGE}/tags`]: () => listOf([]),
  [`GET ${PAGE}/properties`]: () => listOf([]),
  [`GET ${PAGE}/backlinks`]: () => ({ items: [], next: null }),
  [`GET ${PAGE}/public-links`]: () => ({ allowed: "yes", items: [], next: null, above: [] }),
  [`GET ${PAGE}/threads`]: () => ({
    open_threads: 0,
    items: [],
    next: null,
    named: { people: [], pages: [] },
  }),
  [`GET ${WORKSPACE}/members`]: () => listOf([]),
  [`GET ${WORKSPACE}/search/meaning`]: () => ({ is_on: true, destination: null, model: null }),
  [`GET ${WORKSPACE}/notifications/count`]: () => ({ count: "exactly", unread: 0 }),
};

/**
 * Plays the server for this test:
 *
 *     const api = mockApi({ "GET /api/session": () => signedIn() });
 *     …
 *     expect(api.calls("POST /api/auth/logout")).toHaveLength(1);
 *
 * Handlers and their answers have the types of the real routes. A request without a handler is
 * refused, and fails the test, but for `byDefault`. `api.mock` adds handlers or replaces them.
 * When the test ends, its server stops: a request that still waits for an answer is let go, and
 * whatever its code asks afterwards is refused without a word.
 */
export function mockApi(handlers: MockHandlers) {
  const routes: Server = new Map();

  const mock = (more: MockHandlers) => {
    for (const [route, handle] of Object.entries(more)) {
      routes.set(route, { calls: [], ...routes.get(route), pattern: toPattern(route), handle });
    }
  };

  mock({ ...byDefault, ...handlers });
  // In place of what the test played before, if it did.
  if (server !== null) server = routes;
  return { mock, calls: (route: RouteKey): MockCall[] => routes.get(route)?.calls ?? [] };
}

/** The name of the test that runs, for whoever reads why it failed. */
function testName(): string {
  return expect.getState().currentTestName ?? "no test";
}

async function answer(address: string, init: RequestInit = {}): Promise<Response> {
  asked += 1;
  try {
    return await find(address, init);
  } finally {
    answered += 1;
  }
}

async function find(address: string, init: RequestInit): Promise<Response> {
  const url = new URL(address, window.location.href);
  const request = `${init.method ?? "GET"} ${url.pathname}`;
  if (server === null) throw new TestEnded(request);
  for (const mocked of server.values()) {
    const match = mocked.pattern.exec(request);
    if (match === null) continue;
    const call = readCall(match.groups, url, init.body);
    mocked.calls.push(call);
    return toResponse(await untilTheTestEnds(mocked.handle(call), request));
  }
  unmocked.push(`${request}, asked by: ${testName()}`);
  throw new Error(`no mock for ${request}`);
}

/** The address of a request, however `fetch` was given it. */
function addressOf(input: RequestInfo | URL): string {
  if (typeof input === "string") return input;
  return input instanceof URL ? input.href : input.url;
}

/**
 * Puts the tests' server in the place of the network, for good: there is no moment in which code
 * could reach a real one, and none in which a request of one test meets the handlers of another.
 * Called once for a test file, by `setup.ts`.
 */
export function installServer(): void {
  const fetch = (input: RequestInfo | URL, init?: RequestInit) => answer(addressOf(input), init);
  Object.defineProperty(globalThis, "fetch", { configurable: true, writable: true, value: fetch });
}
