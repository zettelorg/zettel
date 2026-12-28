import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { Page, PagePublicLink } from "@/api/types";
import { aPublicLink } from "@/test/sharing";

import { addressOf, open, P, plan, roadmap, serve, titleField, W } from "./testing";

const shown = (page: Page, is_public: boolean): Page => ({
  ...page,
  node: { ...page.node, is_public },
});

const link = aPublicLink();

/** The bar above the page. The heading of the page is a `header` too, and comes after it. */
const topbar = () => {
  const [bar] = screen.getAllByRole("banner", { hidden: true });
  if (bar === undefined) throw new Error("there is no top bar");
  return bar;
};
const mark = () => within(topbar()).queryByText("Public");

describe("the mark of a public page in its top bar", () => {
  it("is there for a page that a link shows, and for no other", async () => {
    const served = serve({ pages: [roadmap, shown(plan, true)] });
    const { router } = await open(addressOf(plan.node), served);
    await titleField();
    expect(mark()).toBeInTheDocument();
    expect(mark()?.closest("[title]")).toHaveAttribute(
      "title",
      "Anybody with the link can read this page, without an account",
    );
    await router.navigate({ to: addressOf(roadmap.node) });
    await screen.findByRole("heading", { level: 1, name: "Roadmap" });
    expect(mark()).not.toBeInTheDocument();
  });

  it("comes from the page's own answer where the tree has not heard of the link", async () => {
    const served = serve();
    await open(addressOf(plan.node), served);
    await titleField();
    expect(mark()).not.toBeInTheDocument();
    // Somebody else made a link: nothing announces it, but the page says it when it is asked.
    served.change(shown(plan, true));
    served.say({ type: "pages_changed", page_ids: [plan.node.id] });
    await waitFor(() => expect(mark()).toBeInTheDocument());
  });

  it("appears when a link is made in the share dialog, in the top bar and in the tree, and goes when it ends", async () => {
    let now: PagePublicLink = { allowed: "yes", link: null, above: [] };
    const served = serve({
      more: {
        [`GET ${P}/access`]: () => ({
          mode: "inherited",
          mine: { level: "full", source: { from: "here" } },
          entries: [],
        }),
        [`GET ${P}/guest-invites`]: () => [],
        [`GET ${W}/members`]: () => [],
        [`GET ${W}/groups`]: () => [],
        [`GET ${P}/public-link`]: () => now,
      },
    });
    served.api.mock({
      [`POST ${P}/public-link`]: () => {
        now = { ...now, link };
        served.change(shown(plan, true));
        return { link, address: `https://notes.example.org/shared/${"cd".repeat(32)}` };
      },
      [`DELETE ${P}/public-link`]: () => {
        now = { ...now, link: null };
        served.change(shown(plan, false));
        return null;
      },
    });
    const { user } = await open(addressOf(plan.node), served);
    await titleField();
    const trees = served.api.calls(`GET ${W}/tree`).length;
    await user.click(screen.getByRole("button", { name: "Share" }));
    const dialog = await screen.findByRole("dialog", { name: "Share “Plan”" });
    await user.click(
      await within(dialog).findByRole("switch", { name: "Share with a public link" }),
    );
    const address = await screen.findByRole("dialog", { name: "Copy the public link" });
    await user.click(within(address).getByRole("button", { name: "I have copied it" }));

    // Nothing announces the link: the tree is read again by the screen that made it.
    await waitFor(() => expect(served.api.calls(`GET ${W}/tree`).length).toBeGreaterThan(trees));
    await waitFor(() =>
      expect(
        screen.getByRole("treeitem", { name: "Plan", hidden: true }),
      ).toHaveAccessibleDescription("Public"),
    );
    expect(mark()).toBeInTheDocument();

    await user.click(within(dialog).getByRole("switch", { name: "Share with a public link" }));
    const question = await screen.findByRole("alertdialog", {
      name: "End the public link of “Plan”?",
    });
    await user.click(within(question).getByRole("button", { name: "End link" }));
    await waitFor(() => expect(mark()).not.toBeInTheDocument());
    await waitFor(() =>
      expect(
        screen.getByRole("treeitem", { name: "Plan", hidden: true }),
      ).not.toHaveAccessibleDescription(),
    );
  });
});
