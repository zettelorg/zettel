import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import type { UserEvent } from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import type { Favorite, Page } from "@/api/types";
import { apiFailure } from "@/test/api-mock";
import { setClientHeight } from "@/test/dom";
import { testId } from "@/test/ids";
import { aWorkspace } from "@/test/people";
import { aPage, general, positions } from "@/test/sharing";
import { holdClosing, holdTurns, turnOrders } from "@/test/turns";

import { addressOf, budget, open, P, plan, roadmap, serve, trashed, type Served } from "./testing";

async function menuOf(user: UserEvent) {
  await user.click(await screen.findByRole("button", { name: "Page actions" }));
  return screen.findByRole("menu");
}

const items = (menu: HTMLElement) =>
  within(menu)
    .getAllByRole("menuitem")
    .map((item) => item.textContent);

async function openMenu(page: Page, served: Served) {
  const app = await open(addressOf(page.node), served);
  await screen.findByRole("heading", { level: 1, name: page.node.title });
  return { ...app, menu: await menuOf(app.user) };
}

describe("the menu of a page", () => {
  it("offers everything to somebody who may change the page", async () => {
    const { menu } = await openMenu(plan, serve());
    expect(items(menu)).toEqual([
      "Add to favourites",
      "Copy link",
      "Duplicate",
      "Export",
      "Other names…",
      "Move to…",
      "Version history",
      "Move to trash",
    ]);
  });

  it("offers a reader the link and their favourites, and nothing that changes the page", async () => {
    const readable: Page = { ...budget, node: { ...budget.node, level: "view" } };
    const above: Page = { ...plan, node: { ...plan.node, level: "view" } };
    const { menu } = await openMenu(readable, serve({ pages: [roadmap, above, readable] }));
    expect(items(menu)).toEqual(["Add to favourites", "Copy link", "Export"]);
  });

  it("offers a guest no copy: the server refuses a guest on a restricted page, and a guest cannot see which are", async () => {
    const guest = { workspaces: [aWorkspace({ role: "guest" })] };
    const mine: Page = { ...budget, node: { ...budget.node, level: "edit" } };
    const above: Page = { ...plan, node: { ...plan.node, level: "edit" } };
    const { menu } = await openMenu(mine, serve({ pages: [roadmap, above, mine], me: guest }));
    expect(items(menu)).toEqual([
      "Add to favourites",
      "Copy link",
      "Export",
      "Other names…",
      "Move to…",
      "Version history",
      "Move to trash",
    ]);
  });

  it("exports the page with what is below it, as either content", async () => {
    const { user, menu } = await openMenu(plan, serve());
    await user.click(within(menu).getByRole("menuitem", { name: "Export" }));
    const markdown = await screen.findByRole("menuitem", { name: "As Markdown" });
    const address = `/api/workspaces/${aWorkspace().id}/pages/${plan.node.id}/export`;
    expect(markdown).toHaveAttribute("href", `${address}?format=markdown`);
    expect(markdown).toHaveAttribute("download");
    expect(screen.getByRole("menuitem", { name: "As HTML" })).toHaveAttribute(
      "href",
      `${address}?format=html`,
    );
  });

  it("copies the address of the page", async () => {
    const { user, menu } = await openMenu(plan, serve());
    await user.click(within(menu).getByRole("menuitem", { name: "Copy link" }));
    expect(await screen.findByText("Link copied")).toBeInTheDocument();
    expect(await navigator.clipboard.readText()).toBe(
      new URL(addressOf(plan.node, "plan"), window.location.href).href,
    );
  });
});

describe("favourites", () => {
  it("are read from what the workspace keeps, and not asked for with every page", async () => {
    const served = serve();
    const { router } = await openMenu(plan, served);
    const asked = served.api.calls("GET /api/workspaces/{workspace_id}/favorites").length;
    await router.navigate({ href: addressOf(budget.node) });
    await screen.findByRole("heading", { level: 1, name: "Budget" });
    await router.navigate({ href: addressOf(plan.node) });
    await screen.findByRole("heading", { level: 1, name: "Plan" });
    expect(served.api.calls("GET /api/workspaces/{workspace_id}/favorites")).toHaveLength(asked);
  });

  it("adds the page, and offers to remove it once the server has it", async () => {
    let favorites: Favorite[] = [];
    const served = serve();
    served.api.mock({
      [`GET /api/workspaces/{workspace_id}/favorites`]: () => favorites,
      [`PUT ${P}/favorite`]: ({ path }) => {
        favorites = [{ page_id: path.page_id, position: positions[0] }];
        return null;
      },
      [`DELETE ${P}/favorite`]: () => {
        favorites = [];
        return null;
      },
    });
    const { user, menu } = await openMenu(plan, served);
    await user.click(within(menu).getByRole("menuitem", { name: "Add to favourites" }));
    expect(await screen.findByText("Added to your favourites")).toBeInTheDocument();
    expect(served.api.calls(`PUT ${P}/favorite`)[0]?.body).toEqual({ order: { to: "last" } });

    const again = await menuOf(user);
    await user.click(within(again).getByRole("menuitem", { name: "Remove from favourites" }));
    expect(await screen.findByText("Removed from your favourites")).toBeInTheDocument();
    expect(served.api.calls(`DELETE ${P}/favorite`)).toHaveLength(1);
  });

  it("says on the page what could not be done, and goes on offering what the server has", async () => {
    const served = serve({ more: { [`PUT ${P}/favorite`]: () => apiFailure("unavailable") } });
    const { user, menu } = await openMenu(plan, served);
    await user.click(within(menu).getByRole("menuitem", { name: "Add to favourites" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      /We don't know if “Plan” was added to your favourites\./,
    );
    const again = await menuOf(user);
    expect(within(again).getByRole("menuitem", { name: "Add to favourites" })).toBeInTheDocument();
  });
});

describe("duplicating", () => {
  const copy = aPage({
    id: testId("PageId", 20),
    title: "Plan (copy)",
    position: positions[1],
  });

  it("asks whether the pages inside come along, opens the copy and says what was left out", async () => {
    const served = serve();
    served.api.mock({
      [`POST ${P}/duplicate`]: () => {
        served.change(copy);
        return { page: copy, skipped_restricted: 2 };
      },
    });
    const { user, menu, router } = await openMenu(plan, served);
    await user.click(within(menu).getByRole("menuitem", { name: "Duplicate" }));
    // The submenu holds the pointer off for a moment after it opens: the key has no such wait.
    expect(await screen.findByRole("menuitem", { name: "This page only" })).toBeInTheDocument();
    (await screen.findByRole("menuitem", { name: "With the pages inside" })).focus();
    await user.keyboard("{Enter}");
    expect(await screen.findByText("Copied “Plan”")).toBeInTheDocument();
    expect(
      screen.getByText("2 restricted pages inside it were left out of the copy."),
    ).toBeInTheDocument();
    expect(served.api.calls(`POST ${P}/duplicate`)[0]?.body).toEqual({ subpages: "all" });
    expect(
      await screen.findByRole("heading", { level: 1, name: "Plan (copy)" }),
    ).toBeInTheDocument();
    expect(router.state.location.pathname).toBe(addressOf(copy.node, "plan-copy"));
  });

  it("copies a page with nothing inside without asking", async () => {
    const served = serve();
    served.api.mock({
      [`POST ${P}/duplicate`]: () => ({ page: copy, skipped_restricted: 0 }),
    });
    const { user, menu } = await openMenu(budget, served);
    await user.click(within(menu).getByRole("menuitem", { name: "Duplicate" }));
    await waitFor(() =>
      expect(served.api.calls(`POST ${P}/duplicate`)[0]?.body).toEqual({ subpages: "none" }),
    );
    expect(await screen.findByText("Copied “Budget”")).toBeInTheDocument();
    expect(screen.queryByText(/left out of the copy/)).not.toBeInTheDocument();
  });
});

describe("moving", () => {
  it("lets a place be chosen, and puts the page last there", async () => {
    const served = serve();
    served.api.mock({
      [`POST ${P}/move`]: () => ({
        ...budget,
        node: { ...budget.node, placement: { at: "root" }, position: positions[2] },
      }),
    });
    const { user, menu } = await openMenu(budget, served);
    await user.click(within(menu).getByRole("menuitem", { name: "Move to…" }));
    const dialog = await screen.findByRole("dialog", { name: "Move “Budget” to" });
    const places = await within(dialog).findByRole("tree", { name: "Where to" });
    act(() => {
      if (places.parentElement !== null) setClientHeight(places.parentElement, 300);
    });
    await user.click(within(places).getByRole("treeitem", { name: "General" }));
    await waitFor(() => expect(served.api.calls(`POST ${P}/move`)).toHaveLength(1));
    expect(served.api.calls(`POST ${P}/move`)[0]?.body).toEqual({
      parent: { in: "space", space_id: general },
      order: { to: "last" },
      access_change: "ask",
    });
    await waitFor(() => expect(dialog).not.toBeInTheDocument());
  });
});

describe("what an entry of the page's menu gives focus to", () => {
  it.each(turnOrders)(
    "is the dialog after “Move to…” while the menu fades, when a %s comes before a %s",
    async (...order) => {
      const { menu } = await openMenu(budget, serve());
      await waitFor(() => expect(menu.contains(document.activeElement)).toBe(true));
      const closed = holdClosing();
      const turns = holdTurns();
      await act(async () => {
        fireEvent.click(within(menu).getByRole("menuitem", { name: "Move to…" }));
        await Promise.resolve();
      });
      // Before anything of them is drawn: the slowest a browser can be.
      await act(async () => {
        for (const turn of order) turns.run(turn);
        await Promise.resolve();
      });
      await closed();
      act(() => turns.release());
      await waitFor(() => expect(screen.queryByRole("menu")).not.toBeInTheDocument());
      const dialog = await screen.findByRole("dialog", { name: "Move “Budget” to" });
      await waitFor(() => expect(dialog.contains(document.activeElement)).toBe(true));
    },
  );
});

describe("moving to the trash", () => {
  it("turns the page into the one in the trash, which can be restored from there", async () => {
    const served = serve();
    served.api.mock({
      [`POST ${P}/trash`]: () => {
        served.change(trashed(plan));
        return null;
      },
    });
    const { user, menu } = await openMenu(plan, served);
    await user.click(within(menu).getByRole("menuitem", { name: "Move to trash" }));
    expect(await screen.findByText("This page is in the trash")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Restore" })).toBeInTheDocument();
    // The button that was pressed is gone with the menu: the focus is on the page, not nowhere.
    await waitFor(() =>
      expect(screen.getByRole("heading", { level: 1, name: "Plan" })).toHaveFocus(),
    );
    expect(screen.getByText("This page was moved to the trash.")).toHaveAttribute("role", "status");
    expect(screen.queryByRole("textbox", { name: "Title" })).not.toBeInTheDocument();
  });
});

describe("what else a page is called", () => {
  const named: Page = { ...plan, node: { ...plan.node, other_names: ["Roadmap 2027"] } };

  it("is shown and changed in a dialog of its own, which sends the names as they are then", async () => {
    const sent: unknown[] = [];
    const served = serve({
      pages: [roadmap, named, budget],
      more: {
        [`PATCH ${P}`]: ({ body }) => {
          sent.push(body);
          return named;
        },
      },
    });
    const { user, menu } = await openMenu(named, served);
    await user.click(within(menu).getByRole("menuitem", { name: "Other names…" }));
    const dialog = await screen.findByRole("dialog", {
      name: `What else “${named.node.title}” is called`,
    });
    expect(await within(dialog).findByRole("listitem")).toHaveTextContent("Roadmap 2027");
    await user.type(within(dialog).getByRole("textbox", { name: "Other names" }), "Q3 plan{Enter}");
    await waitFor(() =>
      expect(sent).toEqual([{ edit: "set_other_names", names: ["Roadmap 2027", "Q3 plan"] }]),
    );
  });

  it("is offered to a reader only where there is something to read, and without a way to change it", async () => {
    const readable: Page = { ...named, node: { ...named.node, level: "view" } };
    const plain: Page = { ...budget, node: { ...budget.node, level: "view" } };
    const served = serve({ pages: [roadmap, readable, plain] });
    const { user, menu } = await openMenu(readable, served);
    await user.click(within(menu).getByRole("menuitem", { name: "Other names…" }));
    const dialog = await screen.findByRole("dialog");
    expect(await within(dialog).findByRole("listitem")).toHaveTextContent("Roadmap 2027");
    expect(within(dialog).queryByRole("textbox")).not.toBeInTheDocument();
  });
});
