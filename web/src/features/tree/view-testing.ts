import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";

import type { Me, Page, PageNode, Space } from "@/api/types";
import { apiFailure, mockApi, type MockHandlers } from "@/test/api-mock";
import { setClientHeight } from "@/test/dom";
import { testId, testTime } from "@/test/ids";
import { signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";
import { mockSockets } from "@/test/socket-mock";

import { pageRef } from "./page-ref";
import { aPart, aSpace } from "./testing";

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
    node,
    state: { state: "live" },
    created_by: null,
    created_at: testTime("2026-12-01T09:00:00Z"),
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
    [`GET ${W}/spaces`]: () => [...spaces],
    [`GET ${W}/favorites`]: () => [],
    [`GET ${W}/recent`]: () => [],
    // The screen of a page asks for the page and tells of the visit, whatever a test is about.
    [`GET ${P}/{page_id}`]: ({ path }) => {
      const node = pages.find(({ id }) => id === path.page_id);
      return node === undefined ? apiFailure("not_found") : aPage(node);
    },
    [`PUT ${P}/{page_id}/visit`]: () => null,
    ...more,
  });
  const app = renderApp(at ?? "/w/family");
  await waitFor(() => {
    if (sockets.length === 0) throw new Error("no socket yet");
  });
  const socket = sockets[0];
  if (socket === undefined) throw new Error("no socket");
  socket.accept();
  const say = (event: object) => {
    socket.deliver(event);
  };
  say({ type: "ready" });
  return { ...app, api, socket, say, user: userEvent.setup() };
}

/** The same, and waits until the tree is drawn in the sidebar. */
export async function openTree(opening: Opening) {
  const app = await openApp(opening);
  return { ...app, tree: await screen.findByRole("tree", { name: "Pages" }) };
}

/** The row of a page or a space, by its name. */
export const row = (name: string) => screen.getByRole("treeitem", { name });
export const rowNames = () =>
  screen.getAllByRole("treeitem").map((item) => item.getAttribute("aria-label"));

/** Gives the list of rows a height, which jsdom has not: room for `rows` rows. */
export function showRows(tree: HTMLElement, rows: number): void {
  const scroller = tree.parentElement;
  if (scroller === null) throw new Error("the tree has no scroller");
  act(() => {
    setClientHeight(scroller, rows * 30);
  });
}
