import type { Me, SessionState, WorkspaceSummary } from "../api/types";
import { testId, testSlug } from "./ids";

export function aWorkspace(changes: Partial<WorkspaceSummary> = {}): WorkspaceSummary {
  return {
    id: testId("WorkspaceId", 1),
    name: "Family",
    slug: testSlug("family"),
    role: "member",
    ...changes,
  };
}

/** Ana, a member of one workspace called Family. */
export function aPerson(changes: Partial<Me> = {}): Me {
  return {
    user_id: testId("UserId", 1),
    email: "ana@example.org",
    display_name: "Ana",
    instance_role: "user",
    workspaces: [aWorkspace()],
    new_workspaces: { state: "allowed" },
    ai: "on",
    searched_elsewhere: false,
    ...changes,
  };
}

/** The answer of `GET /api/session` for Ana, or for whoever `changes` makes of her. */
export function signedIn(changes: Partial<Me> = {}): SessionState {
  return { state: "authenticated", me: aPerson(changes) };
}
