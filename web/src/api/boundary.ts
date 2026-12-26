import type { PersistedClient } from "@tanstack/react-query-persist-client";

import type { WorkspaceEvent } from "./pending-event";
import type { RouteTable } from "./route";
import type { ItemId } from "./types";

/**
 * Where untyped input becomes a wire type. This is the only module eslint lets assert a type, so
 * every place the UI trusts a value instead of checking it is on this page. Keep it small.
 */

/**
 * Every id type, by its brand. `boundary.test.ts` fails if a generated id is missing here or listed
 * under another name.
 */
export interface WireIds {
  ItemId: ItemId;
}

const uuid = /^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/;

/**
 * Reads an id from text the user controls, such as a URL parameter: `parseId("ItemId", params.id)`.
 * `null` when it is not a UUID with hyphens, in either case: the one form the server reads. An id
 * in a response is branded already and needs no parsing.
 *
 * The result is lower case, as the server writes ids, so it equals the same id from a response.
 */
export function parseId<Brand extends keyof WireIds>(
  _brand: Brand,
  raw: string | undefined,
): WireIds[Brand] | null {
  const id = raw?.toLowerCase();
  return id !== undefined && uuid.test(id) ? (id as WireIds[Brand]) : null;
}

/**
 * The body of a successful answer from `route`, for `client.ts` alone (eslint refuses it elsewhere).
 * Trusted, not validated: the table of routes is generated from the Rust types and the documented
 * routes, and `check:gen` fails CI when it is out of date. No assertion is needed: a route's answer
 * is bounded by `unknown` only, so TypeScript takes any value for it.
 */
export function responseBody<Routes extends RouteTable<Routes>, Route extends keyof Routes>(
  _route: Route,
  json: unknown,
): Routes[Route]["response"] {
  return json;
}

/** Every event, with whether it lists pages. */
const events = {
  ready: false,
  resync: false,
  pages_changed: true,
  pages_removed: true,
  tree_changed: false,
  access_changed: false,
  spaces_changed: false,
  members_changed: false,
  workspace_changed: false,
  favorites_changed: false,
} as const satisfies Record<WorkspaceEvent["type"], boolean>;

const isId = (value: unknown) => typeof value === "string" && uuid.test(value);

/**
 * Reads one frame of the workspace socket, or `null` when it is not an event this build knows, as
 * from a server that is newer than this page.
 */
export function socketEvent(frame: unknown): WorkspaceEvent | null {
  if (typeof frame !== "string") return null;
  let event: unknown;
  try {
    event = JSON.parse(frame);
  } catch {
    return null;
  }
  if (typeof event !== "object" || event === null || !("type" in event)) return null;
  const { type } = event;
  if (typeof type !== "string" || !Object.hasOwn(events, type)) return null;
  const listsPages = events[type as WorkspaceEvent["type"]];
  const ids = "page_ids" in event && Array.isArray(event.page_ids) ? event.page_ids : null;
  if (listsPages && !ids?.every(isId)) return null;
  return event as WorkspaceEvent;
}

/**
 * A query cache read back from this browser's disk, or `null` when it is not one. Only its outline
 * is checked: what is inside was a response once, and the `buster` drops a cache of another build.
 */
export function restored(saved: unknown): PersistedClient | null {
  if (typeof saved !== "object" || saved === null) return null;
  if (!("timestamp" in saved && "buster" in saved && "clientState" in saved)) return null;
  const { timestamp, buster, clientState } = saved;
  if (typeof timestamp !== "number" || typeof buster !== "string") return null;
  if (typeof clientState !== "object" || clientState === null) return null;
  const whole = "queries" in clientState && "mutations" in clientState;
  return whole ? (saved as PersistedClient) : null;
}
