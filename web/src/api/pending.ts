import type { ItemId } from "./types";

/**
 * Types the UI needs that `mise run gen` does not write yet, spelled as it will write them. Each
 * one belongs in `./types`: when a generated type of the same name arrives, `pending.test.ts` fails
 * until the one here is gone and its imports read `./types`.
 */

/** A branded id, as ts-rs writes one. */
type Id<Brand extends string> = Record<Exclude<keyof ItemId, keyof string>, Brand> & string;

export type UserId = Id<"UserId">;
export type WorkspaceId = Id<"WorkspaceId">;
export type SpaceId = Id<"SpaceId">;
export type PageId = Id<"PageId">;

declare module "./boundary" {
  interface WireIds {
    UserId: UserId;
    WorkspaceId: WorkspaceId;
    SpaceId: SpaceId;
    PageId: PageId;
  }
}

export type InstanceRole = "user" | "admin";
export type WorkspaceRole = "guest" | "member" | "admin" | "owner";

export interface WorkspaceSummary {
  id: WorkspaceId;
  name: string;
  slug: string;
  role: WorkspaceRole;
}

export interface Me {
  user_id: UserId;
  email: string;
  display_name: string;
  instance_role: InstanceRole;
  /** By name. */
  workspaces: WorkspaceSummary[];
}

export type SessionState =
  | { state: "setup_required" }
  | { state: "anonymous" }
  | { state: "authenticated"; me: Me };

export interface ApiRoutes {
  "GET /api/session": { path: null; query: null; body: null; response: SessionState };
  "POST /api/auth/logout": { path: null; query: null; body: null; response: null };
  "GET /api/workspaces/{workspace_id}": {
    path: { workspace_id: WorkspaceId };
    query: null;
    body: null;
    response: WorkspaceSummary;
  };
}
