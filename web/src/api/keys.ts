import type {
  CompareWith,
  ImportId,
  PageId,
  SpaceId,
  TagId,
  UserId,
  VersionId,
  WorkspaceId,
} from "./types";

/**
 * Every query key. All keys of a workspace start with `keys.workspace(id)`, so invalidating that
 * one reaches everything in the workspace.
 */
export const keys = {
  session: ["session"],
  devices: ["devices"],
  ownDeletion: ["own-deletion"],
  adminUsers: ["admin", "users"],
  userDeletion: (user: UserId) => ["admin", "user-deletion", user],
  adminWorkspaces: ["admin", "workspaces"],
  adminAudit: ["admin", "audit"],
  adminSso: ["admin", "sso"],
  /** The rules of single sign-on that were set in the browser. */
  adminSsoRules: ["admin", "sso-rules"],
  /** What the provider says by itself about people. */
  adminScim: ["admin", "scim"],
  signInMethods: ["sign-in-methods"],
  /** What the server is and offers. It is the same for everybody. */
  info: ["info"],
  accountSignIn: ["account-sign-in"],
  pendingConnection: ["pending-connection"],
  appQuestion: ["app-question"],
  /** What an invite link shows. Its token is not part of the key: keys are stored and logged. */
  invitePreview: ["invite-preview"],
  workspace: (w: WorkspaceId) => ["w", w] as const,
  members: (w: WorkspaceId) => ["w", w, "members"] as const,
  groups: (w: WorkspaceId) => ["w", w, "groups"] as const,
  invites: (w: WorkspaceId) => ["w", w, "invites"] as const,
  tokens: (w: WorkspaceId) => ["w", w, "tokens"] as const,
  tokenActivity: (w: WorkspaceId) => ["w", w, "token-activity"] as const,
  tokenReads: (w: WorkspaceId) => ["w", w, "token-reads"] as const,
  audit: (w: WorkspaceId) => ["w", w, "audit"] as const,
  spaces: (w: WorkspaceId) => ["w", w, "spaces"] as const,
  spaceAccess: (w: WorkspaceId, s: SpaceId) => ["w", w, "spaces", s, "access"] as const,
  spaceAudience: (w: WorkspaceId, s: SpaceId) => ["w", w, "spaces", s, "audience"] as const,
  tree: (w: WorkspaceId) => ["w", w, "tree"] as const,
  page: (w: WorkspaceId, p: PageId) => ["w", w, "page", p] as const,
  /** Below the page: the text it has now, read once to be looked at and not to be worked on. */
  pageText: (w: WorkspaceId, p: PageId) => ["w", w, "page", p, "text"] as const,
  /** Its older versions, and below them what is read of each. */
  versions: (w: WorkspaceId, p: PageId) => ["w", w, "page", p, "versions"] as const,
  versionChanges: (w: WorkspaceId, p: PageId, v: VersionId, compared: CompareWith) =>
    ["w", w, "page", p, "versions", v, compared] as const,
  /**
   * Below the page: its comments. A comment is told as a change to its page and by nothing else,
   * and whoever asks for the page again asks for these with it. Each list of threads and each
   * thread that is read whole begins with this.
   */
  threads: (w: WorkspaceId, p: PageId) => ["w", w, "page", p, "threads"] as const,
  /** Below the page: what the server knows of where its links lead. */
  linkPreviews: (w: WorkspaceId, p: PageId) => ["w", w, "page", p, "link-previews"] as const,
  access: (w: WorkspaceId, p: PageId) => ["w", w, "access", p] as const,
  pageInvites: (w: WorkspaceId, p: PageId) => ["w", w, "page-invites", p] as const,
  /** The public links of a page, without their addresses: those are in no answer that is kept. */
  publicLink: (w: WorkspaceId, p: PageId) => ["w", w, "public-link", p] as const,
  /** Every public link of the workspace, for its admins. */
  publicLinks: (w: WorkspaceId) => ["w", w, "public-links"] as const,
  backlinks: (w: WorkspaceId, p: PageId) => ["w", w, "backlinks", p] as const,
  recovery: (w: WorkspaceId, p: PageId) => ["w", w, "recovery", p] as const,
  /** Everything about tags starts with this: the tags themselves, and which pages have them. */
  tags: (w: WorkspaceId) => ["w", w, "tags"] as const,
  /** The pages of every tag, for when a page gets a tag or loses one. */
  tagged: (w: WorkspaceId) => ["w", w, "tags", "pages"] as const,
  taggedPages: (w: WorkspaceId, t: TagId) => ["w", w, "tags", "pages", t] as const,
  pageTags: (w: WorkspaceId, p: PageId) => ["w", w, "tags", "on-page", p] as const,
  /**
   * Everything about properties starts with this: those of the workspace, what each page has of them,
   * and the databases with their rows.
   */
  properties: (w: WorkspaceId) => ["w", w, "properties"] as const,
  /** What the pages have of them, for when the properties themselves are others. */
  valued: (w: WorkspaceId) => ["w", w, "properties", "on-page"] as const,
  pageProperties: (w: WorkspaceId, p: PageId) => ["w", w, "properties", "on-page", p] as const,
  /** The columns and the views of every database, and below each its rows. */
  databases: (w: WorkspaceId) => ["w", w, "properties", "databases"] as const,
  database: (w: WorkspaceId, p: PageId) => ["w", w, "properties", "databases", p] as const,
  /** The rows of a database, however they are asked for. */
  rows: (w: WorkspaceId, p: PageId) => ["w", w, "properties", "databases", p, "rows"] as const,
  /** And these with that one. */
  imports: (w: WorkspaceId) => ["w", w, "imports"] as const,
  import: (w: WorkspaceId, i: ImportId) => ["w", w, "imports", i] as const,
  importItems: (w: WorkspaceId, i: ImportId) => ["w", w, "imports", i, "items"] as const,
  /** What the assistant is for the reader. `assistantSettingsKeys` start with this. */
  assistant: (w: WorkspaceId) => ["w", w, "assistant"] as const,
  search: (w: WorkspaceId) => ["w", w, "search"] as const,
  /** Where the text of the pages goes for search by meaning. Below `assistant`: the same event says that it is another place. */
  meaning: (w: WorkspaceId) => ["w", w, "assistant", "search"] as const,
  searchState: (w: WorkspaceId) => ["w", w, "search-state"] as const,
  trash: (w: WorkspaceId) => ["w", w, "trash"] as const,
  orphans: (w: WorkspaceId) => ["w", w, "orphans"] as const,
  favorites: (w: WorkspaceId) => ["w", w, "favorites"] as const,
  /** What a person was told in a workspace: the list and the count of what is unread. */
  inbox: (w: WorkspaceId) => ["w", w, "inbox"] as const,
  recent: (w: WorkspaceId) => ["w", w, "recent"] as const,
} as const;
