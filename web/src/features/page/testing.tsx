import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { vi } from "vitest";

import type { Favorite, Me, Page, PageEdit, PageNode, Space } from "@/api/types";
import { apiFailure, mockApi, type MockHandlers } from "@/test/api-mock";
import { testId, testTime } from "@/test/ids";
import { signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";
import { ana, aPage, aSpace, ben, positions } from "@/test/sharing";
import { mockSockets, type MockSocket, textSockets, workspaceSockets } from "@/test/socket-mock";

export const W = "/api/workspaces/{workspace_id}";
export const P = `${W}/pages/{page_id}`;

const digits = (node: Pick<PageNode, "id">) => node.id.replaceAll("-", "");

/** Where a page is shown, by its id alone. Any title before the id leads to the same page. */
export const addressOf = (node: Pick<PageNode, "id">, slug = "") =>
  `/w/family/p/${slug === "" ? "" : `${slug}-`}${digits(node)}`;

/** "Roadmap" at the top of General, with "Plan" in it and "Budget" in that. */
export const roadmap = aPage({
  id: testId("PageId", 9),
  title: "Roadmap",
  placement: { at: "root" },
  position: positions[0],
});
export const plan = aPage({ position: positions[0] });
export const budget = aPage({
  id: testId("PageId", 11),
  title: "Budget",
  icon: "💰",
  placement: { at: "child", parent_id: plan.node.id },
  position: positions[0],
});

/** A page as the server answers for it once it is in the trash. */
export function trashed(page: Page): Page {
  return {
    ...page,
    state: {
      state: "trashed",
      at: testTime("2026-12-22T10:00:00Z"),
      by: { user_id: ben, display_name: "Ben" },
    },
  };
}

export const privateSpace = aSpace({
  id: testId("SpaceId", 2),
  name: "Ana",
  kind: { kind: "private", owner: ana },
  position: positions[1],
});

export interface Serving {
  /** The pages the server has. Those that are not in the trash make up the tree. */
  pages?: readonly Page[];
  spaces?: readonly Space[];
  favorites?: readonly Favorite[];
  me?: Partial<Me>;
  more?: MockHandlers;
}

/**
 * Plays the server of the workspace "Family" for Ana: the tree, the spaces, and each page's own
 * answer. `change` puts another state of a page in its place, or takes the page away.
 */
export function serve({
  pages = [roadmap, plan, budget],
  spaces = [aSpace(), privateSpace],
  favorites = [],
  me,
  more,
}: Serving = {}) {
  const known = new Map(pages.map((page) => [page.node.id, page]));
  const live = () => [...known.values()].filter(({ state }) => state.state === "live");
  const sockets = mockSockets();
  const api = mockApi({
    "GET /api/session": () => signedIn(me),
    [`GET ${W}/tree`]: () => ({ pages: live().map(({ node }) => node), next: null }),
    [`GET ${W}/pages`]: ({ query }) =>
      live()
        .map(({ node }) => node)
        .filter(({ id }) => query["ids"]?.split(",").includes(id)),
    [`GET ${W}/spaces`]: () => [...spaces],
    [`GET ${W}/favorites`]: () => [...favorites],
    [`GET ${W}/recent`]: () => [],
    [`GET ${P}`]: ({ path }) => known.get(path.page_id) ?? apiFailure("not_found"),
    [`PUT ${P}/visit`]: () => null,
    ...more,
  });
  /** Says something on every connection of the workspace. */
  const say = (event: object) => {
    act(() => {
      for (const socket of workspaceSockets(sockets)) {
        socket.accept();
        socket.deliver(event);
      }
    });
  };
  return {
    api,
    sockets,
    say,
    /** The page as the server has it now. */
    now: (page: Page) => known.get(page.node.id) ?? page,
    change: (page: Page) => known.set(page.node.id, page),
    remove: (page: Page) => known.delete(page.node.id),
  };
}

export type Served = ReturnType<typeof serve>;

/** Opens the app at `path`, and says `ready` on the workspace's socket, which loads the tree. */
export async function open(path: string, served: Served) {
  const app = renderApp(path);
  await waitFor(() => {
    if (workspaceSockets(served.sockets).length === 0) throw new Error("no socket yet");
  });
  served.say({ type: "ready" });
  return { ...app, user: userEvent.setup() };
}

/**
 * Plays a server that ends every connection for the text of a page with `code`, as one does whose page has
 * come to that: the ones that are there, and each that comes after them, until `shown` finds what the person
 * is to see of it. The app asks a second time when the first answer came before a screen showed the page:
 * such an end is nobody's, and the screen starts anew.
 */
export async function endText(
  served: Served,
  code: number,
  shown: () => HTMLElement | null,
): Promise<HTMLElement> {
  const told = new Set<MockSocket>();
  let found: HTMLElement | null = null;
  while (found === null) {
    act(() => {
      for (const socket of textSockets(served.sockets)) {
        if (told.has(socket)) continue;
        told.add(socket);
        socket.accept();
        socket.drop(code);
      }
    });
    found = await waitFor(() => {
      const there = shown();
      const isAsked = textSockets(served.sockets).some((socket) => !told.has(socket));
      if (there === null && !isAsked)
        throw new Error("the page shows nothing of it, and asks no more");
      return there;
    });
  }
  return found;
}

/** The field the title of the page is typed in. */
export const titleField = () => screen.findByRole("textbox", { name: "Title" });

/** The breadcrumbs, as text, one entry for each step. */
export function crumbs(): string[] {
  const nav = screen.getByRole("navigation", { name: "Breadcrumb" });
  return [...nav.querySelectorAll("li")].map((item) => item.textContent.replace(/\/$/, ""));
}

/** An answer of `PATCH` for a page: the page with the edit made, as the server makes it. */
export function edited(page: Page, edit: PageEdit): Page {
  const { node } = page;
  switch (edit.edit) {
    case "set_title":
      return { ...page, node: { ...node, title: edit.title.trim() } };
    case "set_icon":
      return { ...page, node: { ...node, icon: edit.icon } };
    case "clear_icon":
      return { ...page, node: { ...node, icon: null } };
    case "set_other_names":
      return { ...page, node: { ...node, other_names: edit.names } };
  }
}

/**
 * A server that makes the edits it is sent to `page`, tells the workspace of each as a server
 * does, and keeps what it was sent.
 */
export function editing(page: Page = plan, served: Served = serve()) {
  const sent: PageEdit[] = [];
  served.api.mock({
    [`PATCH ${P}`]: ({ body }) => {
      sent.push(body);
      const next = edited(served.now(page), body);
      served.change(next);
      // After the answer, as it comes on the workspace's own connection.
      setTimeout(() => served.say({ type: "pages_changed", page_ids: [next.node.id] }), 0);
      return next;
    },
  });
  /** The titles it was sent, in the order they came. */
  const titles = () => sent.flatMap((edit) => (edit.edit === "set_title" ? [edit.title] : []));
  return { ...served, sent, titles };
}

/**
 * Types into the title in a way that the clock never sends: an input method is composing, which
 * holds the text in the field. Whatever is sent after this was sent because of what happened next.
 */
export async function typeHeld(user: UserEvent, text: string) {
  const field = await titleField();
  fireEvent.compositionStart(field);
  await user.type(field, text);
  return field;
}

/** The window is hidden: its tab is switched away from, or it is about to be closed. */
export function hideWindow() {
  vi.spyOn(document, "visibilityState", "get").mockReturnValue("hidden");
  act(() => {
    document.dispatchEvent(new Event("visibilitychange"));
  });
}
