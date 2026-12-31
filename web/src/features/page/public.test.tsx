import { act, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { Page, PagePublicLinks } from "@/api/types";
import { listOf } from "@/test/lists";
import { aWorkspace } from "@/test/people";
import { aPublicLink } from "@/test/sharing";

import { addressOf, open, P, plan, roadmap, serve, titleField, W } from "./testing";

const shown = (page: Page, is_public: boolean): Page => ({
  ...page,
  node: { ...page.node, is_public },
});

// A server that keeps no address: the one it hands out is shown once, and its dialog holds on.
const link = aPublicLink({ address: "shown_once" });

const ADDRESS = `https://notes.example.org/shared/${"cd".repeat(32)}`;

/**
 * The server of "Plan" for somebody with full access to it: it makes and ends a public link of
 * the page, and tells the workspace of it after the answer, as it tells everybody who can open
 * the page, the maker too.
 */
function linking() {
  let now: PagePublicLinks = { allowed: "yes", items: [], next: null, above: [] };
  const served = serve({
    more: {
      [`GET ${P}/access`]: () => ({
        mode: "inherited",
        mine: { level: "full", source: { from: "here" } },
        entries: [],
      }),
      [`GET ${P}/guest-invites`]: () => listOf([]),
      [`GET ${W}/members`]: () => listOf([]),
      [`GET ${W}/groups`]: () => listOf([]),
      [`GET ${P}/public-links`]: () => now,
    },
  });
  const told = () =>
    setTimeout(() => served.say({ type: "pages_changed", page_ids: [plan.node.id] }), 0);
  served.api.mock({
    [`POST ${P}/public-links`]: () => {
      now = { ...now, items: [link] };
      served.change(shown(served.now(plan), true));
      told();
      return { link, address: ADDRESS };
    },
    [`DELETE ${P}/public-links/{link_id}`]: () => {
      now = { ...now, items: [] };
      served.change(shown(served.now(plan), false));
      told();
      return null;
    },
  });
  return served;
}

/** Opens "Plan" and its share dialog, makes a public link, and answers with both dialogs. */
async function makeLink(served: ReturnType<typeof linking>) {
  const app = await open(addressOf(plan.node), served);
  await titleField();
  await app.user.click(screen.getByRole("button", { name: "Share" }));
  const dialog = await screen.findByRole("dialog", { name: "Share “Plan”" });
  await app.user.click(await within(dialog).findByRole("button", { name: "New link…" }));
  const form = await screen.findByRole("dialog", { name: "New public link" });
  await app.user.click(within(form).getByRole("button", { name: "Make link" }));
  const address = await screen.findByRole("dialog", { name: "Copy the public link" });
  return { ...app, dialog, address };
}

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

  it("is a word at every width for somebody without a Share button, and beside that button only where there is room", async () => {
    const guest = { workspaces: [aWorkspace({ role: "guest" })] };
    const first = await open(
      addressOf(plan.node),
      serve({ pages: [roadmap, shown(plan, true)], me: guest }),
    );
    await titleField();
    expect(screen.queryByRole("button", { name: /^Share/ })).not.toBeInTheDocument();
    // Nothing else on a narrow screen says it to them: a `title` is nothing a finger can reach.
    expect(mark()).toBeVisible();
    expect(mark()?.closest("[title]")?.className).not.toMatch(/sr-only/);
    first.unmount();

    await open(addressOf(plan.node), serve({ pages: [roadmap, shown(plan, true)] }));
    await titleField();
    // The button carries the globe on a narrow screen, and its dialog says the rest.
    expect(screen.getByRole("button", { name: /^Share/ })).toBeInTheDocument();
    expect(mark()?.closest("[title]")).toHaveClass("max-shell:sr-only");
  });

  const inTree = () => screen.getByRole("treeitem", { name: "Plan", hidden: true });

  it("comes and goes for somebody who has the page open when the workspace says that it changed, in the bar and in the tree together", async () => {
    const served = serve();
    await open(addressOf(plan.node), served);
    await titleField();
    expect(mark()).not.toBeInTheDocument();
    // Somebody else made a link, and the server tells whoever can open the page.
    served.change(shown(plan, true));
    served.say({ type: "pages_changed", page_ids: [plan.node.id] });
    await waitFor(() => expect(mark()).toBeInTheDocument());
    // The bar reads the row of the tree: one cannot say it without the other.
    expect(inTree()).toHaveAccessibleDescription("Public");

    served.change(shown(plan, false));
    served.say({ type: "pages_changed", page_ids: [plan.node.id] });
    await waitFor(() => expect(mark()).not.toBeInTheDocument());
    expect(inTree()).not.toHaveAccessibleDescription();
  });

  it("appears when a link is made in the share dialog, in the top bar and in the tree, and goes when it ends", async () => {
    const served = linking();
    const { user, dialog, address } = await makeLink(served);
    await user.click(within(address).getByRole("button", { name: "I have copied it" }));

    await waitFor(() => expect(inTree()).toHaveAccessibleDescription("Public"));
    expect(mark()).toBeInTheDocument();
    // The screen that made the link read nothing again by itself: the tree is not loaded anew.
    expect(served.api.calls(`GET ${W}/tree`)).toHaveLength(1);

    await user.click(
      await within(dialog).findByRole("button", { name: "Actions for the link without a name" }),
    );
    await user.click(await screen.findByRole("menuitem", { name: "End link…" }));
    const question = await screen.findByRole("alertdialog", {
      name: "End the link without a name of “Plan”?",
    });
    await user.click(within(question).getByRole("button", { name: "End link" }));
    await waitFor(() => expect(mark()).not.toBeInTheDocument());
    await waitFor(() => expect(inTree()).not.toHaveAccessibleDescription());
  });
});

describe("the dialog with the address of a new public link", () => {
  const asking = (address: HTMLElement) => within(address).queryByRole("alert");

  it("is left as it is when the address of the page follows a new title behind it", async () => {
    const served = linking();
    const { user, router, address } = await makeLink(served);
    // Somebody gives the page another title while the address of the link is shown. A moment
    // later the address of the page follows it, which the app does by itself.
    const now = served.now(plan);
    served.change({ ...now, node: { ...now.node, title: "Plan B" } });
    served.say({ type: "pages_changed", page_ids: [plan.node.id] });
    await waitFor(
      () => {
        // Nobody left and nobody asked to close it: it does not ask whether to give the link up.
        expect(asking(address)).not.toBeInTheDocument();
        expect(router.state.location.pathname).toBe(addressOf(plan.node, "plan-b"));
      },
      { timeout: 3000 },
    );
    expect(asking(address)).not.toBeInTheDocument();
    expect(within(address).getByLabelText("Public link")).toHaveValue(ADDRESS);
    await user.click(within(address).getByRole("button", { name: "I have copied it" }));
    await waitFor(() => expect(address).not.toBeInTheDocument());
  });

  it("asks when the person is on their way to another screen, and keeps them here", async () => {
    const served = linking();
    served.api.mock({ [`GET ${W}/trash`]: () => ({ items: [], next: null }) });
    const { router, address } = await makeLink(served);
    const here = router.state.location.pathname;
    // It never arrives, so there is nothing to wait for.
    act(() => void router.navigate({ to: "/w/$slug/trash", params: { slug: "family" } }));
    await waitFor(() =>
      expect(asking(address)).toHaveTextContent(
        "Close without the address? It cannot be shown again.",
      ),
    );
    expect(router.state.location.pathname).toBe(here);
    expect(within(address).getByLabelText("Public link")).toHaveValue(ADDRESS);
  });
});
