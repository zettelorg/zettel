import type { PageId, SpaceId, WorkspaceId } from "./types";

/**
 * Every query key. All keys of a workspace start with `keys.workspace(id)`, so invalidating that
 * one reaches everything in the workspace.
 */
export const keys = {
  session: ["session"],
  devices: ["devices"],
  adminUsers: ["admin", "users"],
  adminAudit: ["admin", "audit"],
  adminSso: ["admin", "sso"],
  signInMethods: ["sign-in-methods"],
  accountSignIn: ["account-sign-in"],
  pendingConnection: ["pending-connection"],
  /** What an invite link shows. Its token is not part of the key: keys are stored and logged. */
  invitePreview: ["invite-preview"],
  workspace: (w: WorkspaceId) => ["w", w] as const,
  members: (w: WorkspaceId) => ["w", w, "members"] as const,
  groups: (w: WorkspaceId) => ["w", w, "groups"] as const,
  invites: (w: WorkspaceId) => ["w", w, "invites"] as const,
  tokens: (w: WorkspaceId) => ["w", w, "tokens"] as const,
  audit: (w: WorkspaceId) => ["w", w, "audit"] as const,
  spaces: (w: WorkspaceId) => ["w", w, "spaces"] as const,
  spaceAccess: (w: WorkspaceId, s: SpaceId) => ["w", w, "spaces", s, "access"] as const,
  tree: (w: WorkspaceId) => ["w", w, "tree"] as const,
  page: (w: WorkspaceId, p: PageId) => ["w", w, "page", p] as const,
  access: (w: WorkspaceId, p: PageId) => ["w", w, "access", p] as const,
  pageInvites: (w: WorkspaceId, p: PageId) => ["w", w, "page-invites", p] as const,
  pageFiles: (w: WorkspaceId, p: PageId) => ["w", w, "page-files", p] as const,
  backlinks: (w: WorkspaceId, p: PageId) => ["w", w, "backlinks", p] as const,
  recovery: (w: WorkspaceId, p: PageId) => ["w", w, "recovery", p] as const,
  trash: (w: WorkspaceId) => ["w", w, "trash"] as const,
  orphans: (w: WorkspaceId) => ["w", w, "orphans"] as const,
  favorites: (w: WorkspaceId) => ["w", w, "favorites"] as const,
  recent: (w: WorkspaceId) => ["w", w, "recent"] as const,
} as const;
