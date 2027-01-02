import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { nodeOf } from "@/api/page-node";
import type { Page } from "@/api/types";
import { apiFailure } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { inPage } from "@/test/pages";
import { aPage, positions } from "@/test/sharing";
import { testId } from "@/test/ids";

import { addressOf, budget, open, P, plan, roadmap, serve, type Served } from "./testing";

const TURN = `POST ${P}/database` as const;
const travel = aPage({
  id: testId("PageId", 12),
  title: "Travel",
  ...inPage(plan.id),
  sort_key: positions[1],
});

async function menuOf(page: Page, served: Served) {
  const app = await open(addressOf(page), served);
  await screen.findByRole("heading", { level: 1, name: page.title });
  await app.user.click(await screen.findByRole("button", { name: "Page actions" }));
  return { ...app, menu: await screen.findByRole("menu") };
}

async function ask(page: Page, served: Served) {
  const { user, menu } = await menuOf(page, served);
  await user.click(within(menu).getByRole("menuitem", { name: "Turn into a database…" }));
  const dialog = await screen.findByRole("alertdialog", {
    name: `Turn “${page.title}” into a database?`,
  });
  return { user, dialog };
}

describe("turning a page into a database", () => {
  it("says first how many pages become rows, that the text stays, and that nothing turns it back", async () => {
    const served = serve({ pages: [roadmap, plan, budget, travel] });
    const { user, dialog } = await ask(plan, served);
    expect(dialog).toHaveTextContent("The 2 pages inside it become its rows");
    expect(dialog).toHaveTextContent("So does any page inside it that you cannot open.");
    expect(dialog).toHaveTextContent("Its text stays, below the table.");
    expect(dialog).toHaveTextContent("This cannot be undone");
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
    expect(served.api.calls(TURN)).toHaveLength(0);
  });

  it("asks the server once, and the page is a database then", async () => {
    const served = serve({ pages: [roadmap, plan, budget] });
    served.api.mock({
      [TURN]: ({ path }) => {
        expect(path.page_id).toBe(plan.id);
        const turned: Page = { ...plan, kind: "database" };
        served.change(turned);
        return { ...turned, columns: [], views: [], deleted: [] };
      },
    });
    const { user, dialog } = await ask(plan, served);
    expect(dialog).toHaveTextContent("The page inside it becomes its row");
    await user.click(within(dialog).getByRole("button", { name: "Turn into a database" }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
    expect(served.api.calls(TURN)).toHaveLength(1);
    // It can be turned no second time.
    await user.click(await screen.findByRole("button", { name: "Page actions" }));
    const menu = await screen.findByRole("menu");
    expect(within(menu).queryByRole("menuitem", { name: /^Turn into/ })).toBeNull();
  });

  it("says in the dialog why it is still a page", async () => {
    const served = serve({
      more: { [TURN]: () => apiFailure("forbidden", { message: "you may not" }) },
    });
    const { user, dialog } = await ask(budget, served);
    expect(dialog).toHaveTextContent("It gets a table without rows.");
    expect(dialog).toHaveTextContent("pages inside it that you cannot open, they become its rows");
    await user.click(within(dialog).getByRole("button", { name: "Turn into a database" }));
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      /^The page was not turned into a database\./,
    );
  });

  it("is not offered before the tree says how many pages are inside", async () => {
    const tree = deferred();
    const pages = [roadmap, plan, budget, travel];
    const answer = async () => {
      await tree.promise;
      return { items: pages.map(nodeOf), next: null };
    };
    const served = serve({ pages, more: { "GET /api/workspaces/{workspace_id}/tree": answer } });
    const { user, menu } = await menuOf(plan, served);
    expect(within(menu).getByRole("menuitem", { name: "Move to…" })).toBeInTheDocument();
    expect(within(menu).queryByRole("menuitem", { name: /^Turn into/ })).toBeNull();
    tree.resolve();
    await user.click(await within(menu).findByRole("menuitem", { name: /^Turn into/ }));
    expect(await screen.findByRole("alertdialog")).toHaveTextContent("The 2 pages inside it");
  });

  it("is offered only to somebody with full access", async () => {
    const mine: Page = { ...budget, level: "edit" };
    const { menu } = await menuOf(mine, serve({ pages: [roadmap, plan, mine] }));
    expect(within(menu).getByRole("menuitem", { name: "Move to…" })).toBeInTheDocument();
    expect(within(menu).queryByRole("menuitem", { name: /^Turn into/ })).toBeNull();
  });
});
