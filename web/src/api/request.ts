import { createRequest } from "./client";
import type { JsonRoutes, RouteInput } from "./route";
import type { ApiRoutes } from "./types";

type Routes = JsonRoutes<ApiRoutes>;

export type RouteKey = keyof Routes;

/** What `request` takes for a route: exactly its parts that are not `null`. */
export type RequestInput<Route extends RouteKey> = RouteInput<Routes[Route]>;

/**
 * Asks the server: `await request("GET /api/session", {}, signal)`. It throws an `ApiError` for an
 * answer that is not 2xx. Pass a query's `signal`, so that a query nobody needs any more is
 * cancelled; leave it out for a write.
 *
 * Files are not for it: a browser loads one from its address, and `fetch` cannot tell how far an upload is.
 */
export const request = createRequest<Routes>();
