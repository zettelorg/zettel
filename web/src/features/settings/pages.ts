import { lazy } from "react";

import type { PageName } from "./access";

/**
 * The code of each page of a workspace's settings, as a chunk of its own. So opening one page
 * does not load the others, and neither do the account's and the server's pages, which use only
 * the parts in `shared/`.
 */
const code = {
  general: () => import("./general/general"),
  members: () => import("./members/members"),
  groups: () => import("./groups/groups"),
  invites: () => import("./invites/invites"),
  links: () => import("./links/links"),
  tokens: () => import("./tokens/tokens"),
  audit: () => import("./audit/audit"),
  search: () => import("./search/search"),
} satisfies Record<PageName, () => Promise<unknown>>;

/** Starts loading a page's code, for a link to it that is about to be followed. */
export function preloadPage(page: PageName): void {
  // A failure shows when the page is opened, and is tried again then.
  void code[page]().catch(() => undefined);
}

export const GeneralPage = lazy(async () => ({ default: (await code.general()).GeneralPage }));
export const MembersPage = lazy(async () => ({ default: (await code.members()).MembersPage }));
export const GroupsPage = lazy(async () => ({ default: (await code.groups()).GroupsPage }));
export const InvitesPage = lazy(async () => ({ default: (await code.invites()).InvitesPage }));
export const PublicLinksPage = lazy(async () => ({
  default: (await code.links()).PublicLinksPage,
}));
export const TokensPage = lazy(async () => ({ default: (await code.tokens()).TokensPage }));
export const AuditPageView = lazy(async () => ({ default: (await code.audit()).AuditPageView }));
export const SearchIndexPage = lazy(async () => ({
  default: (await code.search()).SearchIndexPage,
}));
