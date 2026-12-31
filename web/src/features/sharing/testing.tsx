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

import type { AccessEntry, AccessLevel, Invite, PageSharing } from "@/api/types";
import { mockApi, type MockHandlers } from "@/test/api-mock";
import { daysFromNow, testId } from "@/test/ids";
import { listOf } from "@/test/lists";
import { aWorkspace, signedIn } from "@/test/people";
import { freshQueryClient } from "@/test/render-app";
import { ana, aPage, ben, design, family, general, groups, gus, page_id } from "@/test/sharing";
import { mockSockets } from "@/test/socket-mock";
import { UiProvider } from "@/ui";

export {
  ana,
  aPage,
  aSpace,
  ben,
  cy,
  design,
  general,
  gus,
  page_id,
  workspace_id,
} from "@/test/sharing";

export const W = "/api/workspaces/{workspace_id}";
export const P = `${W}/pages/{page_id}`;

/** The changes to a line. `direct` is only the level: nobody keeps anything without it, but the reader. */
interface LineChanges extends Partial<Omit<AccessEntry, "direct">> {
  direct?: AccessLevel | null;
}

export function anEntry(
  grantee: AccessEntry["grantee"],
  name: string,
  { direct = "edit", ...changes }: LineChanges = {},
): AccessEntry {
  return {
    grantee,
    name,
    level: "edit",
    source: { from: "here" },
    is_capped: false,
    direct: direct === null ? null : { level: direct, without: null, mine_without: "full" },
    ...changes,
  };
}

/** Who can open the page. The reader has full access by name, unless it says otherwise. */
export type SharedWith = Omit<PageSharing, "mine"> & Partial<Pick<PageSharing, "mine">>;

/** What the server answers: the same, with what the reader can do. */
export function answered(sharing: SharedWith): PageSharing {
  return { mine: { level: "full", source: { from: "here" } }, ...sharing };
}

const fromGeneral = { from: "space", space_id: general, name: "General" } as const;

/** A page that only inherits: everyone edits through the space, Ana has full access there. */
export const inherited = answered({
  mode: "inherited",
  entries: [
    anEntry({ kind: "everyone" }, "Family", { source: fromGeneral, direct: null }),
    anEntry({ kind: "user", user_id: ana }, "Ana", {
      level: "full",
      source: fromGeneral,
      direct: null,
    }),
  ],
});

/** A page with a list of its own: Ana, Ben, the guest Gus and the group Design. */
export const restricted = answered({
  mode: "restricted",
  entries: [
    anEntry({ kind: "user", user_id: ana }, "Ana", { level: "full", direct: "full" }),
    anEntry({ kind: "user", user_id: ben }, "Ben", { level: "comment", direct: "comment" }),
    anEntry({ kind: "user", user_id: gus }, "Gus", { level: "view", direct: "view" }),
    anEntry({ kind: "group", group_id: design }, "Design", { level: "view", direct: "view" }),
  ],
});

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
export function serveSharing(sharing: SharedWith, more: MockHandlers = {}, page = aPage()) {
  let now = sharing;
  const sockets = mockSockets();
  const api = mockApi({
    "GET /api/session": () => signedIn({ workspaces: [aWorkspace({ role: "owner" })] }),
    [`GET ${P}`]: () => page,
    [`GET ${P}/access`]: () => answered(now),
    [`GET ${P}/guest-invites`]: () => listOf([]),
    [`GET ${W}/members`]: () => listOf(family),
    [`GET ${W}/groups`]: () => listOf(groups),
    ...more,
  });
  return {
    api,
    sockets,
    change: (next: SharedWith) => {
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
