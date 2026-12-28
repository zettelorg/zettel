import type { MockHandlers } from "./api-mock";

const W = "/api/workspaces/{workspace_id}";
const noEntries = () => ({ entries: [], next: null });

/**
 * What the settings, account and server screens ask for when they open, answered with nothing.
 * For a test that is about something else and only passes through one of them:
 *
 *     mockApi({ "GET /api/session": () => signedIn(), ...emptySettings });
 */
export const emptySettings: MockHandlers = {
  [`GET ${W}/members`]: () => [],
  [`GET ${W}/groups`]: () => [],
  [`GET ${W}/invites`]: () => [],
  [`GET ${W}/public-links`]: () => ({ allowed: "yes", links: [], next: null }),
  [`GET ${W}/tokens`]: () => [],
  [`GET ${W}/token-activity`]: noEntries,
  [`GET ${W}/token-reads`]: () => [],
  [`GET ${W}/spaces`]: () => [],
  [`GET ${W}/audit`]: noEntries,
  [`GET ${W}/search/state`]: () => ({
    state: { index: "ready" },
    size_kib: 0,
    written_at: null,
  }),
  "GET /api/me/sessions": () => [],
  "GET /api/me/sign-in": () => ({ password: "set", providers: [] }),
  "GET /api/admin/users": () => [],
  "GET /api/admin/audit": noEntries,
};
