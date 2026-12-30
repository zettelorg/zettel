import type { PersistedClient } from "@tanstack/react-query-persist-client";

import { limits } from "./limits";
import type { RouteTable } from "./route";
import type {
  AccessLevel,
  AccessListId,
  AiConnectionId,
  AiConversationId,
  AiTurnId,
  ApiTokenId,
  AppSignInChallenge,
  AppSignInId,
  AppSignInState,
  AuditEntryId,
  BlockId,
  ChangeKey,
  CommentId,
  ConnectionId,
  Day,
  EditRefusal,
  FileId,
  GroupId,
  ImportId,
  InviteId,
  LinkPreviewId,
  NotificationId,
  InviteToken,
  Made,
  PageId,
  PageNode,
  PageServerMessage,
  PageVersion,
  Position,
  PublicLinkId,
  PublicLinkSecret,
  ResetToken,
  ScimSecret,
  SearchCursor,
  SessionId,
  SetupToken,
  SpaceId,
  SsoRuleId,
  StorageState,
  TagId,
  OptionId,
  PropertyId,
  ViewId,
  ThreadId,
  Timestamp,
  TokenActivityId,
  TrashCursor,
  UserId,
  VersionId,
  WorkspaceEvent,
  WorkspaceId,
  WorkspaceSlug,
} from "./types";

/**
 * Where untyped input becomes a wire type. This is the only module eslint lets assert a type, so
 * every place the UI trusts a value instead of checking it is on this page. Keep it small.
 */

/**
 * Every id that is a UUID, by its brand. `boundary.test.ts` fails if a generated id is missing here and
 * in `WireTexts`, or listed under another name.
 */
export interface WireIds {
  AccessListId: AccessListId;
  AiConnectionId: AiConnectionId;
  AiConversationId: AiConversationId;
  AiTurnId: AiTurnId;
  ApiTokenId: ApiTokenId;
  AppSignInId: AppSignInId;
  AuditEntryId: AuditEntryId;
  CommentId: CommentId;
  ConnectionId: ConnectionId;
  FileId: FileId;
  GroupId: GroupId;
  ImportId: ImportId;
  InviteId: InviteId;
  LinkPreviewId: LinkPreviewId;
  NotificationId: NotificationId;
  PageId: PageId;
  PublicLinkId: PublicLinkId;
  SessionId: SessionId;
  SpaceId: SpaceId;
  SsoRuleId: SsoRuleId;
  TagId: TagId;
  OptionId: OptionId;
  PropertyId: PropertyId;
  ViewId: ViewId;
  ThreadId: ThreadId;
  TokenActivityId: TokenActivityId;
  UserId: UserId;
  VersionId: VersionId;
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
 * typing it, the names that a document gives its blocks and comments, and a position as a test or a saved
 * answer holds it. The server makes every position; nothing here can make a new one.
 */
interface WireTexts {
  AppSignInChallenge: AppSignInChallenge;
  AppSignInState: AppSignInState;
  BlockId: BlockId;
  Day: Day;
  InviteToken: InviteToken;
  PageVersion: PageVersion;
  Position: Position;
  PublicLinkSecret: PublicLinkSecret;
  ResetToken: ResetToken;
  ScimSecret: ScimSecret;
  SearchCursor: SearchCursor;
  SetupToken: SetupToken;
  TrashCursor: TrashCursor;
  WorkspaceSlug: WorkspaceSlug;
}

const token = /^[0-9a-f]{64}$/;

/**
 * The id of a block or a mention, by the one rule of the server: its characters and its
 * length are the server's own, which `tsc` compares with `limits`. Every character of them stands for
 * itself between the brackets, the hyphen because it is the first.
 */
const nameInDocument = new RegExp(`^[${limits.id_alphabet}]{1,${limits.id_chars}}$`);

const shapes = {
  // The desktop app makes both, and the browser is given them with the address that it opens.
  AppSignInChallenge: token,
  AppSignInState: token,
  BlockId: nameInDocument,
  // The form alone: whether the month has that day is for whoever read it from somebody's typing.
  Day: /^\d{4}-\d{2}-\d{2}$/,
  InviteToken: token,
  // The server makes every one. Here it is only what a test's server answers with.
  PageVersion: /^[0-9a-f]{48}$/,
  Position: /^[0-9A-Za-z]{2,200}$/,
  PublicLinkSecret: token,
  ResetToken: token,
  // The same: a person carries it to their sign-in provider, and never back.
  ScimSecret: token,
  // The server makes every one, and reads its own. Here it is only what a test's server answers with.
  SearchCursor: /^[0-9A-Za-z_=-]{1,200}$/,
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
  inbox_changed: false,
  tags_changed: false,
  values_changed: true,
  properties_changed: false,
} as const satisfies Record<WorkspaceEvent["type"], boolean>;

/** The object that `text` is the JSON of, or `null` when it is something else. */
function object(text: string): object | null {
  try {
    const value: unknown = JSON.parse(text);
    return typeof value === "object" ? value : null;
  } catch {
    return null;
  }
}

const isId = (value: unknown) => typeof value === "string" && uuid.test(value);

/** Everything a change can make, with the field that names it. */
const idOfMade = {
  page: "page_id",
  copy: "page_id",
  space: "space_id",
  group: "group_id",
  workspace: "workspace_id",
  file: "file_id",
  files: "page_id",
  tag: "tag_id",
  import: "import_id",
  invite: "invite_id",
  token: "token_id",
  ai_connection: "connection_id",
  ai_conversation: "conversation_id",
  public_link: "public_link_id",
  thread: "thread_id",
  comment: "comment_id",
  property: "property_id",
  option: "option_id",
  view: "view_id",
} as const satisfies Record<Made["kind"], string>;

/** Those that come with a number. */
const countOfMade = new Map([
  ["copy", "skipped_restricted"],
  ["files", "copied"],
]);

/** What an error says that a change has made, or `null` when it is nothing this build knows. */
export function madeBy(value: unknown): Made | null {
  if (typeof value !== "object" || value === null || !("kind" in value)) return null;
  const { kind } = value;
  if (typeof kind !== "string" || !Object.hasOwn(idOfMade, kind)) return null;
  const ids = new Map<string, unknown>(Object.entries(value));
  const count = countOfMade.get(kind);
  const hasAll = count === undefined || typeof ids.get(count) === "number";
  return hasAll && isId(ids.get(idOfMade[kind as Made["kind"]])) ? (value as Made) : null;
}

/**
 * Reads one frame of the workspace socket, or `null` when it is not an event this build knows, as
 * from a server that is newer than this page.
 */
export function socketEvent(frame: unknown): WorkspaceEvent | null {
  if (typeof frame !== "string") return null;
  const event = object(frame);
  if (event === null || !("type" in event)) return null;
  const { type } = event;
  if (typeof type !== "string" || !Object.hasOwn(events, type)) return null;
  const listsPages = events[type as WorkspaceEvent["type"]];
  const ids = "page_ids" in event && Array.isArray(event.page_ids) ? event.page_ids : null;
  if (listsPages && !ids?.every(isId)) return null;
  return event as WorkspaceEvent;
}

/**
 * Calls the handler that `on` has for an event. The type of `on` says that there is one for every
 * event, and what each takes. TypeScript cannot see that the one named by `event.type` takes this
 * event, so that is said here, once, instead of a `case` for each in what every page loads first.
 */
export function handEvent(
  on: {
    [Type in WorkspaceEvent["type"]]: (event: Extract<WorkspaceEvent, { type: Type }>) => void;
  },
  event: WorkspaceEvent,
): void {
  (on[event.type] as (event: WorkspaceEvent) => void)(event);
}

const levels = { view: true, comment: true, edit: true, full: true } as const satisfies Record<
  AccessLevel,
  true
>;
const refusals = {
  not_allowed: true,
  update_too_large: true,
  document_full: true,
  invalid: true,
  paused: true,
} as const satisfies Record<EditRefusal, true>;
const storageStates = { ok: true, degraded: true } as const satisfies Record<StorageState, true>;

const isWordOf = (words: object, word: unknown) =>
  typeof word === "string" && Object.hasOwn(words, word);

/** Of each message, whether its other fields say something that this build knows. */
const pageMessages = {
  ready: (field) => isWordOf(levels, field("level")),
  level: (field) => isWordOf(levels, field("level")),
  refused: (field) => Number.isInteger(field("first")) && isWordOf(refusals, field("reason")),
  storage: (field) => isWordOf(storageStates, field("state")),
} as const satisfies Record<
  PageServerMessage["type"],
  (field: (name: string) => unknown) => boolean
>;

/**
 * Reads the JSON in a frame of a page's socket, or `null` when it is not a message this build knows, as
 * from a server that is newer than this page.
 */
export function pageServerMessage(text: string): PageServerMessage | null {
  const message = object(text);
  if (message === null) return null;
  const fields = new Map<string, unknown>(Object.entries(message));
  const type = fields.get("type");
  if (typeof type !== "string" || !Object.hasOwn(pageMessages, type)) return null;
  const isKnown = pageMessages[type as PageServerMessage["type"]]((name) => fields.get(name));
  return isKnown ? (message as PageServerMessage) : null;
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
