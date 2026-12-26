import type { PersistedClient } from "@tanstack/react-query-persist-client";

import type { RouteTable } from "./route";
import type {
  AccessListId,
  ApiTokenId,
  AuditEntryId,
  ChangeKey,
  ConnectionId,
  Day,
  GroupId,
  InviteId,
  InviteToken,
  Made,
  PageId,
  PageNode,
  Position,
  ResetToken,
  SessionId,
  SetupToken,
  SpaceId,
  Timestamp,
  TokenActivityId,
  TrashCursor,
  UserId,
  WorkspaceEvent,
  WorkspaceId,
  WorkspaceSlug,
} from "./types";

/**
 * Where untyped input becomes a wire type. This is the only module eslint lets assert a type, so
 * every place the UI trusts a value instead of checking it is on this page. Keep it small.
 */

/**
 * Every id type, by its brand. `boundary.test.ts` fails if a generated id is missing here or listed
 * under another name.
 */
export interface WireIds {
  AccessListId: AccessListId;
  ApiTokenId: ApiTokenId;
  AuditEntryId: AuditEntryId;
  ConnectionId: ConnectionId;
  GroupId: GroupId;
  InviteId: InviteId;
  PageId: PageId;
  SessionId: SessionId;
  SpaceId: SpaceId;
  TokenActivityId: TokenActivityId;
  UserId: UserId;
  WorkspaceId: WorkspaceId;
}

const uuid = /^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/;

/**
 * Reads an id from text the user controls, such as a URL parameter: `parseId("PageId", params.id)`.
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
 * A new name for a change: a random UUID. Made of random bytes, because `crypto.randomUUID` is only
 * there on a page that came over HTTPS, and a server at home is often reached without.
 */
export function newChangeKey(): ChangeKey {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  // The bits that say which kind of UUID it is: version 4, variant 1.
  bytes[6] = ((bytes[6] ?? 0) & 0x0f) | 0x40;
  bytes[8] = ((bytes[8] ?? 0) & 0x3f) | 0x80;
  const hex = Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
  return hex.replace(/^(.{8})(.{4})(.{4})(.{4})/, "$1-$2-$3-$4-") as ChangeKey;
}

/**
 * Other branded text that does not come in a response: what a person brings along, in a link or by
 * typing it, and a position as a test or a saved answer holds it. The server makes every position;
 * nothing here can make a new one.
 */
interface WireTexts {
  Day: Day;
  InviteToken: InviteToken;
  Position: Position;
  ResetToken: ResetToken;
  SetupToken: SetupToken;
  TrashCursor: TrashCursor;
  WorkspaceSlug: WorkspaceSlug;
}

const token = /^[0-9a-f]{64}$/;

const shapes = {
  // A day in UTC, as a test holds one: the server sends them, and the app never makes one.
  Day: /^\d{4}-\d{2}-\d{2}$/,
  InviteToken: token,
  Position: /^[0-9A-Za-z]{2,200}$/,
  ResetToken: token,
  SetupToken: token,
  // Microseconds and the id of a page, as a test or a saved answer holds a place in the trash.
  TrashCursor: /^\d{1,19}_[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/,
  WorkspaceSlug: /^[a-z0-9](?:[a-z0-9-]{0,46}[a-z0-9])?$/,
} as const satisfies Record<keyof WireTexts, RegExp>;

/**
 * Reads the token of a link, `parseText("InviteToken", location.hash.slice(1))`, or a workspace
 * address somebody typed. `null` when the server would refuse it anyway.
 */
export function parseText<Brand extends keyof WireTexts>(
  brand: Brand,
  raw: string | undefined,
): WireTexts[Brand] | null {
  return raw !== undefined && shapes[brand].test(raw) ? (raw as WireTexts[Brand]) : null;
}

/**
 * A moment of this browser's clock in the server's form, with its six digits after the second, so
 * that it compares as text with the times in a response: `invite.expires_at < timestamp(new Date())`.
 */
export function timestamp(at: Date): Timestamp {
  return at.toISOString().replace(/Z$/, "000Z") as Timestamp;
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

/** Everything a change can make, with the field that names it. */
const idOfMade = {
  page: "page_id",
  copy: "page_id",
  space: "space_id",
  group: "group_id",
  workspace: "workspace_id",
  invite: "invite_id",
  token: "token_id",
} as const satisfies Record<Made["kind"], string>;

/** What an error says that a change has made, or `null` when it is nothing this build knows. */
export function madeBy(value: unknown): Made | null {
  if (typeof value !== "object" || value === null || !("kind" in value)) return null;
  const { kind } = value;
  if (typeof kind !== "string" || !Object.hasOwn(idOfMade, kind)) return null;
  const ids = new Map<string, unknown>(Object.entries(value));
  const hasAll = kind !== "copy" || typeof ids.get("skipped_restricted") === "number";
  return hasAll && isId(ids.get(idOfMade[kind as Made["kind"]])) ? (value as Made) : null;
}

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

/** The head of a tree that was saved in parts: which build wrote it, when, and how much there is. */
export interface SavedTreeHead {
  buster: string;
  /** When the server last answered before it was written. */
  timestamp: number;
  complete: boolean;
  /** How many parts follow, and how many pages they hold in all. */
  parts: number;
  pages: number;
}

/** The head of a saved tree read back from this browser's disk, or `null` when it is not one. */
export function restoredTreeHead(saved: unknown): SavedTreeHead | null {
  if (typeof saved !== "object" || saved === null) return null;
  const { buster, timestamp, complete, parts, pages } = saved as Partial<SavedTreeHead>;
  const whole =
    typeof buster === "string" &&
    typeof timestamp === "number" &&
    typeof complete === "boolean" &&
    Number.isInteger(parts) &&
    Number.isInteger(pages);
  return whole ? (saved as SavedTreeHead) : null;
}

/**
 * One part of a saved tree, or `null` when it is no list. Like the rest of a copy, what is inside
 * was a response once, and the head's `buster` drops a tree of another build.
 */
export function restoredPages(saved: unknown): PageNode[] | null {
  return Array.isArray(saved) ? (saved as PageNode[]) : null;
}
