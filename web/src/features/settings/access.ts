import type { WorkspaceRole } from "@/api/types";

/** The pages of a workspace's settings, by the last part of their address. */
export type PageName =
  | "general"
  | "members"
  | "groups"
  | "invites"
  | "links"
  | "tokens"
  | "audit"
  | "search";

/**
 * The least role that may open each page. The navigation lists a page by it, and the page itself
 * says who may open it to anyone else who arrives by its address. The server decides again.
 */
export const leastRole: Record<PageName, WorkspaceRole> = {
  general: "guest",
  members: "member",
  groups: "member",
  invites: "admin",
  links: "admin",
  tokens: "guest",
  audit: "admin",
  search: "admin",
};
