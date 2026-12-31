import { waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";

import type { Me, Page, PageNode, Space } from "@/api/types";
import { pageRef } from "@/features/tree";

import { apiFailure, mockApi, type MockHandlers } from "./api-mock";
import { testId, testTime } from "./ids";
import { listOf } from "./lists";
import { aPart, aSpace, whereIs } from "./pages";
import { signedIn } from "./people";
import { renderApp } from "./render-app";
import { mockSockets, workspaceSockets } from "./socket-mock";

/** The app opened in a workspace, against a server the test plays. For every screen below `/w/$slug`. */

export const W = "/api/workspaces/{workspace_id}";
export const P = `${W}/pages`;

/** The team space "Engineering" and Ana's own private space. */
export const engineering = aSpace(1, { name: "Engineering" });
export const mine = aSpace(2, {
  name: "Ana",
  kind: { kind: "private", owner: testId("UserId", 1) },
});

export function aPage(node: PageNode): Page {
  return {
    ...node,
    state: { state: "live" },
    created_by: null,
    created_at: testTime("2026-12-01T09:00:00Z"),
    ...whereIs(node),
  };
}

/** Where the page `node` is shown. */
export const addressOf = (node: Pick<PageNode, "id" | "title">) => `/w/family/p/${pageRef(node)}`;

export interface Opening {
  pages: readonly PageNode[];
  spaces?: readonly Space[];
  /** Where the app is opened. The home of the workspace, unless a test says otherwise. */
  at?: string;
  me?: Partial<Me>;
  more?: MockHandlers;
}

/**
 * Opens the workspace "Family" as Ana, on a server with these pages, and says `ready` on its
 * socket. The sidebar may not be drawn yet: on a narrow screen it is a drawer.
 */
export async function openApp({ pages, spaces = [engineering, mine], at, me, more }: Opening) {
  const sockets = mockSockets();
  const api = mockApi({
    "GET /api/session": () => signedIn(me),
    [`GET ${W}/tree`]: () => aPart(pages),
    [`GET ${W}/spaces`]: () => listOf([...spaces]),
    [`GET ${W}/favorites`]: () => listOf([]),
    [`GET ${W}/recent`]: () => listOf([]),
    // The screen of a page asks for the page and tells of the visit, whatever a test is about.
    [`GET ${P}/{page_id}`]: ({ path }) => {
      const node = pages.find(({ id }) => id === path.page_id);
      return node === undefined ? apiFailure("not_found") : aPage(node);
    },
    [`PUT ${P}/{page_id}/visit`]: () => null,
    // The quick switcher asks for the text of pages too, whatever a test types into it.
    [`POST ${W}/search`]: () => ({ items: [], read_as: [], index: { index: "ready" }, next: null }),
    ...more,
  });
  const app = renderApp(at ?? "/w/family");
  // Not that of a page, which has one of its own for its text.
  const socket = await waitFor(() => {
    const [found] = workspaceSockets(sockets);
    if (found === undefined) throw new Error("no socket yet");
    return found;
  });
  socket.accept();
  const say = (event: object) => {
    socket.deliver(event);
  };
  say({ type: "ready" });
  return { ...app, api, socket, sockets, say, user: userEvent.setup() };
}
