import type { MockHandlers } from "./api-mock";
import { listOf } from "./lists";

const W = "/api/workspaces/{workspace_id}";
const nothing = () => listOf<never>([]);

/**
 * What the settings, account and server screens ask for when they open, answered with nothing.
 * For a test that is about something else and only passes through one of them:
 *
 *     mockApi({ "GET /api/session": () => signedIn(), ...emptySettings });
 */
export const emptySettings: MockHandlers = {
  [`GET ${W}/members`]: nothing,
  [`GET ${W}/groups`]: nothing,
  [`GET ${W}/invites`]: nothing,
  [`GET ${W}/public-links`]: () => ({ allowed: "yes", items: [], next: null }),
  [`GET ${W}/tokens`]: nothing,
  [`GET ${W}/token-activity`]: nothing,
  [`GET ${W}/token-reads`]: nothing,
  [`GET ${W}/spaces`]: nothing,
  [`GET ${W}/audit`]: nothing,
  [`GET ${W}/search/state`]: () => ({
    state: { index: "ready" },
    size_kib: 0,
    written_at: null,
  }),
  "GET /api/me/sessions": nothing,
  "GET /api/me/sign-in": () => ({ password: "set", providers: [] }),
  "GET /api/admin/users": nothing,
  "GET /api/admin/audit": nothing,
};
