import { fireEvent, screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { Page, PageNode } from "@/api/types";
import { mockApi } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { listOf } from "@/test/lists";
import { signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";
import { holdClock, passes } from "@/test/rest";
import { aPage, aSpace, positions } from "@/test/sharing";
import { mockSockets, workspaceSockets } from "@/test/socket-mock";

import { INTENT_AFTER_MS } from "./page-intent";

const W = "/api/workspaces/{workspace_id}";
const plan = aPage({ placement: { at: "root" }, position: positions[0] });
const budget = aPage({
  id: testId("PageId", 11),
  title: "Budget",
  placement: { at: "root" },
  position: positions[1],
});

/** The home of Family with two pages in the tree, and a server that counts who asks for a page. */
async function openHome() {
  const sockets = mockSockets();
  const pages = new Map<PageNode["id"], Page>([plan, budget].map((page) => [page.node.id, page]));
  const asked: string[] = [];
  mockApi({
    "GET /api/session": () => signedIn(),
    [`GET ${W}/tree`]: () => ({ items: [plan.node, budget.node], next: null }),
    [`GET ${W}/spaces`]: () => listOf([aSpace()]),
    [`GET ${W}/favorites`]: () => listOf([]),
    [`GET ${W}/recent`]: () => listOf([]),
    [`GET ${W}/pages/{page_id}`]: ({ path }) => {
      const page = pages.get(path.page_id) ?? plan;
      asked.push(page.node.title);
      return page;
    },
    [`PUT ${W}/pages/{page_id}/visit`]: () => null,
  });
  const app = renderApp("/w/family");
  await waitFor(() => expect(workspaceSockets(sockets)).not.toHaveLength(0));
  const [socket] = workspaceSockets(sockets);
  socket?.accept();
  socket?.deliver({ type: "ready" });
  const row = (name: string) => screen.findByRole("treeitem", { name });
  await row("Plan");
  return { ...app, asked, row };
}

describe("pointing at a page", () => {
  it("asks for it after a moment, once, before any click", async () => {
    const { asked, row } = await openHome();
    holdClock();
    fireEvent.pointerOver(await row("Plan"));
    expect(asked).toEqual([]);
    await waitFor(() => expect(asked).toEqual(["Plan"]));
    fireEvent.pointerOver(await row("Plan"));
    await passes(INTENT_AFTER_MS * 2);
    expect(asked).toEqual(["Plan"]);
  });

  it("asks for nothing when the pointer only passes over", async () => {
    const { asked, row } = await openHome();
    const [first, second] = [await row("Plan"), await row("Budget")];
    const elsewhere = screen.getByRole("heading", { level: 1 });
    holdClock();
    // In one go: looking for a row in between can take longer than the moment that counts.
    fireEvent.pointerOver(first);
    fireEvent.pointerOver(second);
    fireEvent.pointerOver(elsewhere);
    await passes(INTENT_AFTER_MS * 3);
    expect(asked).toEqual([]);
  });

  it("asks for the page the focus rests on", async () => {
    const { asked, row } = await openHome();
    (await row("Budget")).focus();
    await waitFor(() => expect(asked).toEqual(["Budget"]));
  });

  it("has the answer when the page is opened, and asks no second time", async () => {
    const { asked, row, router } = await openHome();
    fireEvent.pointerOver(await row("Plan"));
    await waitFor(() => expect(asked).toEqual(["Plan"]));
    fireEvent.click(await row("Plan"));
    expect(await screen.findByRole("textbox", { name: "Title" })).toHaveValue("Plan");
    expect(router.state.location.pathname).toMatch(/\/p\/plan-/);
    expect(asked).toEqual(["Plan"]);
  });
});
