import type { GetPath, GetRoutes } from "./routes";
import type {
  AccessListId,
  ApiTokenId,
  AuditEntryId,
  GroupId,
  InviteId,
  InviteToken,
  PageId,
  ResetToken,
  SessionId,
  SetupToken,
  SpaceId,
  UserId,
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
  GroupId: GroupId;
  InviteId: InviteId;
  PageId: PageId;
  SessionId: SessionId;
  SpaceId: SpaceId;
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

/** Other branded text that a person can bring along, in a link or by typing it. */
interface WireTexts {
  InviteToken: InviteToken;
  ResetToken: ResetToken;
  SetupToken: SetupToken;
  WorkspaceSlug: WorkspaceSlug;
}

const token = /^[0-9a-f]{64}$/;

const shapes = {
  InviteToken: token,
  ResetToken: token,
  SetupToken: token,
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
 * The body of a successful `GET path`, for `client.ts` alone (eslint refuses it elsewhere). Trusted,
 * not validated: the types are generated from the Rust ones (`check:gen` fails CI on drift), and
 * `tooling/routes.test.ts` holds each path to the type the server documents for it.
 */
export function responseBody<Path extends GetPath>(_path: Path, json: unknown): GetRoutes[Path] {
  return json as GetRoutes[Path];
}
