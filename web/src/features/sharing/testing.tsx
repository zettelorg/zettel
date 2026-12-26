import { QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { render } from "@testing-library/react";
import { Suspense, type ReactNode } from "react";
import { vi } from "vitest";

import type {
  AccessEntry,
  Group,
  Invite,
  Member,
  Page,
  PageSharing,
  Space,
  WorkspaceRole,
} from "@/api/types";
import { request } from "@/api/request";
import { mockApi, type MockHandlers } from "@/test/api-mock";
import { daysFromNow, testId, testTime } from "@/test/ids";
import { aWorkspace, signedIn } from "@/test/people";
import { freshQueryClient } from "@/test/render-app";
import { mockSockets } from "@/test/socket-mock";
import { UiProvider } from "@/ui";

export const W = "/api/workspaces/{workspace_id}";
export const P = `${W}/pages/{page_id}`;

export const workspace_id = testId("WorkspaceId", 1);
export const page_id = testId("PageId", 10);

/** Ana is user 1, and the one at the screen. */
export const ana = testId("UserId", 1);
export const ben = testId("UserId", 2);
export const cy = testId("UserId", 3);
export const gus = testId("UserId", 4);
export const design = testId("GroupId", 1);
export const general = testId("SpaceId", 1);

/**
 * Positions come from the server only, so nothing in the app can make one. This asks a stand-in
 * for three, in order, the way the app gets them.
 */
async function threePositions(): Promise<
  [Space["position"], Space["position"], Space["position"]]
> {
  const answer = ["a0", "a1", "a2"].map((position) => ({ position }));
  vi.stubGlobal("fetch", () => Promise.resolve(Response.json(answer)));
  const [first, second, third] = await request("GET /api/workspaces/{workspace_id}/spaces", {
    path: { workspace_id },
  });
  vi.unstubAllGlobals();
  if (first === undefined || second === undefined || third === undefined) {
    throw new Error("the stand-in answered with too few positions");
  }
  return [first.position, second.position, third.position];
}

export const positions = await threePositions();

function aMember(user_id: Member["user_id"], display_name: string, role: WorkspaceRole): Member {
  return {
    user_id,
    display_name,
    email: `${display_name.toLowerCase()}@example.org`,
    role,
    joined_at: testTime("2026-11-02T09:00:00Z"),
    account: null,
  };
}

/** Ana the owner, Ben the admin, Cy the member and Gus the guest. */
export const family: Member[] = [
  aMember(ana, "Ana", "owner"),
  aMember(ben, "Ben", "admin"),
  aMember(cy, "Cy", "member"),
  aMember(gus, "Gus", "guest"),
];

export const groups: Group[] = [{ id: design, name: "Design", member_ids: [ben, cy] }];

/** "Plan", a page under "Roadmap" in the space General, as Ana sees it. */
export function aPage(changes: Partial<Page["node"]> = {}): Page {
  return {
    node: {
      id: page_id,
      space_id: general,
      placement: { at: "child", parent_id: testId("PageId", 9) },
      position: positions[0],
      title: "Plan",
      icon: null,
      level: "full",
      updated_at: testTime("2026-12-20T10:00:00Z"),
      ...changes,
    },
    state: { state: "live" },
    created_by: { user_id: ana, display_name: "Ana" },
    created_at: testTime("2026-12-01T10:00:00Z"),
  };
}

export function aSpace(changes: Partial<Space> = {}): Space {
  return {
    id: general,
    kind: { kind: "team" },
    name: "General",
    icon: null,
    position: positions[0],
    level: "full",
    ...changes,
  };
}

export function anEntry(
  grantee: AccessEntry["grantee"],
  name: string,
  changes: Partial<AccessEntry> = {},
): AccessEntry {
  return {
    grantee,
    name,
    level: "edit",
    source: { from: "this_page" },
    direct: "edit",
    ...changes,
  };
}

const fromGeneral = { from: "space", space_id: general, name: "General" } as const;

/** A page that only inherits: everyone edits through the space, Ana has full access there. */
export const inherited: PageSharing = {
  mode: "inherited",
  entries: [
    anEntry({ kind: "everyone" }, "Family", { source: fromGeneral, direct: null }),
    anEntry({ kind: "user", user_id: ana }, "Ana", {
      level: "full",
      source: fromGeneral,
      direct: null,
    }),
  ],
};

/** A page with a list of its own: Ana, Ben, the guest Gus and the group Design. */
export const restricted: PageSharing = {
  mode: "restricted",
  entries: [
    anEntry({ kind: "user", user_id: ana }, "Ana", { level: "full", direct: "full" }),
    anEntry({ kind: "user", user_id: ben }, "Ben", { level: "comment", direct: "comment" }),
    anEntry({ kind: "user", user_id: gus }, "Gus", { level: "view", direct: "view" }),
    anEntry({ kind: "group", group_id: design }, "Design", { level: "view", direct: "view" }),
  ],
};

export function aGuestInvite(changes: Partial<Invite> = {}): Invite {
  return {
    id: testId("InviteId", 1),
    grant: { kind: "page", page_id, level: "comment" },
    label: "dee@example.org",
    created_at: daysFromNow(-1),
    expires_at: daysFromNow(6),
    status: { status: "pending" },
    ...changes,
  };
}

/**
 * Plays the server for the share dialog of "Plan", with Ana signed in as `role`. `sharing` is what
 * the page answers with until `change` replaces it, as the server does after a change.
 */
export function serveSharing(sharing: PageSharing, more: MockHandlers = {}, page = aPage()) {
  let now = sharing;
  const sockets = mockSockets();
  const api = mockApi({
    "GET /api/session": () => signedIn({ workspaces: [aWorkspace({ role: "owner" })] }),
    [`GET ${P}`]: () => page,
    [`GET ${P}/access`]: () => now,
    [`GET ${P}/guest-invites`]: () => [],
    [`GET ${W}/members`]: () => family,
    [`GET ${W}/groups`]: () => groups,
    ...more,
  });
  return {
    api,
    sockets,
    change: (next: PageSharing) => {
      now = next;
    },
  };
}

/** Draws `node` as a screen of the workspace Family, with what the app puts around every screen. */
export function renderInWorkspace(node: ReactNode) {
  const client = freshQueryClient();
  const root = createRootRoute();
  const screen = createRoute({
    getParentRoute: () => root,
    path: "/w/$slug",
    component: () => <Suspense>{node}</Suspense>,
  });
  const router = createRouter({
    routeTree: root.addChildren([screen]),
    history: createMemoryHistory({ initialEntries: ["/w/family"] }),
  });
  const view = render(
    <QueryClientProvider client={client}>
      <UiProvider>
        <RouterProvider router={router} />
      </UiProvider>
    </QueryClientProvider>,
  );
  return { ...view, queryClient: client };
}
