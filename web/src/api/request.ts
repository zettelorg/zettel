import { createRequest } from "./client";
import type { ApiRoutes } from "./pending";
import type { RouteInput } from "./route";

export type RouteKey = keyof ApiRoutes;

/** What `request` takes for a route: exactly its parts that are not `null`. */
export type RequestInput<Route extends RouteKey> = RouteInput<ApiRoutes[Route]>;

/**
 * Asks the server: `await request("GET /api/session", {}, signal)`. It throws an `ApiError` for an
 * answer that is not 2xx. Pass a query's `signal`, so that a query nobody needs any more is
 * cancelled; leave it out for a write.
 */
export const request = createRequest<ApiRoutes>();
