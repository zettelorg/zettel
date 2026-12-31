import { Editor } from "@tiptap/core";
import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";

import { nodeOf } from "@/api/page-node";
import type { AccessLevel, Page } from "@/api/types";
import { apiFailure, mockApi, type MockHandlers } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { listOf } from "@/test/lists";
import { signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";
import { aPage, aSpace, positions } from "@/test/sharing";
import { workspaceSockets } from "@/test/socket-mock";

import { select } from "../fuzz/client";
import { FakeSite } from "../session/testing/fake-site";
import { atTop } from "@/test/pages";
// jsdom lays nothing out: this gives whatever asks where the caret is an answer.
import "../ui/testing";

const W = "/api/workspaces/{workspace_id}";
const P = `${W}/pages/{page_id}`;

/** "Plan" and "Notes", two pages at the top of the space General. */
export const plan = aPage({ ...atTop(), sort_key: positions[0] });
export const notes = aPage({
  id: testId("PageId", 11),
  title: "Notes",
  ...atTop(),
  sort_key: positions[1],
});

const digits = (page: Page) => page.id.replaceAll("-", "");
export const addressOf = (page: Page) => `/w/family/p/${digits(page)}`;

export interface Opening {
  at?: Page;
  /** What the socket of a page says the person may do. */
  level?: AccessLevel;
  /** Whether the server answers when the page joins. A test can let it answer later. */
  answering?: boolean;
  more?: MockHandlers;
}

/**
 * The whole app on a page, against a server that answers for the pages and has a socket for the
 * text of each. `pages` are the ones the server knows: taking one out makes it "not found".
 */
export async function openApp({
  at = plan,
  level = "edit",
  answering = true,
  more = {},
}: Opening = {}) {
  const site = new FakeSite();
  site.level = level;
  // Before anything can connect: a socket that is open by then would have its answer already.
  site.server(at.id).isAnswering = answering;
  const sockets = site.install();
  // The page that is opened as it was given: it may be "Plan" with something else said of it.
  const known = new Map([plan, notes, at].map((page) => [page.id, page]));
  const api = mockApi({
    "GET /api/session": () => signedIn(),
    [`GET ${W}/tree`]: () => ({ items: [...known.values()].map(nodeOf), next: null }),
    [`GET ${W}/spaces`]: () => listOf([aSpace()]),
    [`GET ${W}/favorites`]: () => listOf([]),
    [`GET ${W}/recent`]: () => listOf([]),
    [`GET ${P}`]: ({ path }) => known.get(path.page_id) ?? apiFailure("not_found"),
    [`PUT ${P}/visit`]: () => null,
    [`GET ${P}/files`]: () => ({ items: [], next: null }),
    // A page that cannot be read asks for its last version. There is none that could be.
    [`GET ${P}/recovery`]: () => apiFailure("not_found"),
    // Asked when somebody marks text: nobody helps with it here.
    [`GET ${W}/assistant`]: () => ({ state: "off", why: "not_offered" }),
    ...more,
  });
  const app = renderApp(addressOf(at));
  await waitFor(() => {
    if (workspaceSockets(sockets).length === 0) throw new Error("no socket of the workspace yet");
  });
  act(() => {
    for (const socket of sockets) {
      socket.accept();
      socket.deliver({ type: "ready" });
    }
  });
  return { ...app, site, api, known, server: site.server(at.id), user: userEvent.setup() };
}

export type OpenApp = Awaited<ReturnType<typeof openApp>>;

/** The text of the page on screen, once it is there. */
export const pageText = () => screen.findByRole("textbox", { name: "Page text" });

/** The editor behind the text on screen. Tiptap keeps it on its element. */
export async function shownEditor(): Promise<Editor> {
  const text = await pageText();
  const editor: unknown = "editor" in text ? text.editor : null;
  if (!(editor instanceof Editor)) throw new Error("The text has no editor");
  return editor;
}

/** Types at an offset of a line, as a person would with the caret there. */
export async function typeAt(line: number, offset: number, text: string): Promise<void> {
  const editor = await shownEditor();
  act(() => {
    select({ editor }, line, offset);
    editor.view.dispatch(editor.state.tr.insertText(text));
  });
}

/** What the top bar says about the changes on the page, or `null` while it says nothing. */
export function saveState(): string | null {
  const said = document.querySelector("[data-save-state]");
  return said?.getAttribute("title") ?? null;
}

/** Lets what is on its way arrive, and the screen follow. */
export async function settle({ site }: Pick<OpenApp, "site">): Promise<void> {
  await act(async () => {
    await site.quiet();
  });
}
