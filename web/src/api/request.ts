import { createRequest } from "./client";
import type { RouteInput } from "./route";
import type { ApiRoutes } from "./types";

export type RouteKey = keyof ApiRoutes;

/** What `request` takes for a route: exactly its parts that are not `null`. */
export type RequestInput<Route extends RouteKey> = RouteInput<ApiRoutes[Route]>;

/**
 * Asks the server: `await request("GET /api/session", {}, signal)`. It throws an `ApiError` for an
 * answer that is not 2xx. Pass a query's `signal`, so that a query nobody needs any more is
 * cancelled; leave it out for a write.
 */
const send = createRequest<ApiRoutes>();

/** The requests that sign somebody in to this browser, or begin to. */
const signIns: ReadonlySet<RouteKey> = new Set<RouteKey>([
  "POST /api/auth/login",
  "POST /api/auth/sso/{provider}/start",
  "POST /api/auth/connect",
  "POST /api/auth/invites/accept",
  "POST /api/setup",
]);

let beforeSignIn: () => Promise<void> = () => Promise.resolve();

/**
 * `ready` is waited for before every request that signs somebody in, and the request is not sent
 * when it fails: whatever the last person left behind at the server is settled first.
 */
export function holdSignIns(ready: () => Promise<void>): void {
  beforeSignIn = ready;
}

export const request: typeof send = async (route, input, signal) => {
  if (signIns.has(route)) await beforeSignIn();
  return send(route, input, signal);
};
