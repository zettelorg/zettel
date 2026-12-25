import type { GetPath, GetRoutes } from "./routes";
import type {
  AccessListId,
  ApiTokenId,
  AuditEntryId,
  GroupId,
  InviteId,
  ItemId,
  PageId,
  SessionId,
  SpaceId,
  UserId,
  WorkspaceId,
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
  ItemId: ItemId;
  PageId: PageId;
  SessionId: SessionId;
  SpaceId: SpaceId;
  UserId: UserId;
  WorkspaceId: WorkspaceId;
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
 * The body of a successful `GET path`, for `client.ts` alone (eslint refuses it elsewhere). Trusted,
 * not validated: the types are generated from the Rust ones (`check:gen` fails CI on drift), and
 * `tooling/routes.test.ts` holds each path to the type the server documents for it.
 */
export function responseBody<Path extends GetPath>(_path: Path, json: unknown): GetRoutes[Path] {
  return json as GetRoutes[Path];
}
