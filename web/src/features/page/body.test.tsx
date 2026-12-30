import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { Page } from "@/api/types";
import { keys } from "@/api/keys";
import { deferred } from "@/test/deferred";
import { testId } from "@/test/ids";
import { asMade } from "@/test/pages";
import { signedIn } from "@/test/people";
import { holdClock, passes } from "@/test/rest";
import { aPage } from "@/test/sharing";

import { addressOf, budget, editing, open, plan, roadmap, serve, titleField, W } from "./testing";

const main = () => within(screen.getByRole("main"));

describe("the pages inside a page", () => {
  it("are listed with their icons, and lead to them", async () => {
    const { user, router } = await open(addressOf(plan.node), serve());
    await titleField();
    const link = main().getByRole("link", { name: /Budget/ });
    expect(link).toHaveTextContent("💰");
    await user.click(link);
    expect(await titleField()).toHaveValue("Budget");
    expect(router.state.location.pathname).toBe(addressOf(budget.node, "budget"));
  });

  it("can be added to by whoever may change the page, and the new one opens to be named", async () => {
    const made = aPage({
      id: testId("PageId", 30),
      title: "",
      placement: { at: "child", parent_id: budget.node.id },
    });
    const answer = deferred();
    const served = serve();
    served.api.mock({
      [`POST ${W}/pages`]: async () => {
        await answer.promise;
        served.change(made);
        return asMade(made);
      },
    });
    const { user } = await open(addressOf(budget.node), served);
    await titleField();
    expect(main().queryByRole("heading", { name: "Pages inside" })).not.toBeInTheDocument();
    await user.click(main().getByRole("button", { name: "New page inside" }));
    // Listed at once, and leading nowhere until the server has made it.
    expect(await main().findByText("Untitled")).toBeInTheDocument();
    expect(main().queryByRole("link", { name: "Untitled" })).not.toBeInTheDocument();
    expect(served.api.calls(`POST ${W}/pages`)[0]?.body).toEqual({
      parent: { in: "page", page_id: budget.node.id },
      order: { to: "last" },
      title: "",
      icon: null,
    });
    answer.resolve();
    // The new page opens, and its title has the focus: it is there to be named.
    await waitFor(async () => expect(await titleField()).toHaveValue(""));
    await waitFor(async () => expect(await titleField()).toHaveFocus());
    expect(document.title).toBe("Untitled · Zettel");
  });

  it("are not offered to add to for a reader, and say nothing when there are none", async () => {
    const readable: Page = { ...budget, node: { ...budget.node, level: "view" } };
    await open(addressOf(budget.node), serve({ pages: [roadmap, plan, readable] }));
    await screen.findByRole("heading", { level: 1, name: "Budget" });
    expect(main().queryByRole("button", { name: "New page inside" })).not.toBeInTheDocument();
    expect(main().queryByText("Pages inside")).not.toBeInTheDocument();
  });
});

describe("arriving at a page", () => {
  it("puts the focus on the heading of a page that has a title, as on every screen", async () => {
    const { user } = await open(addressOf(plan.node), serve());
    await titleField();
    await user.click(main().getByRole("link", { name: /Budget/ }));
    await waitFor(() =>
      expect(screen.getByRole("heading", { level: 1, name: "Budget" })).toHaveFocus(),
    );
  });
});

describe("the address of a page", () => {
  it("follows the title once it has rested, and the page and the focus stay", async () => {
    const served = editing();
    const { user, router } = await open(addressOf(plan.node, "an-older-title"), served);
    const field = await titleField();
    // The address it was opened with held an older title: it is put right.
    await waitFor(() => expect(router.state.location.pathname).toBe(addressOf(plan.node, "plan")), {
      timeout: 3000,
    });
    await user.type(field, " B");
    await waitFor(
      () => expect(router.state.location.pathname).toBe(addressOf(plan.node, "plan-b")),
      { timeout: 3000 },
    );
    expect(await titleField()).toBe(field);
    expect(field).toHaveFocus();
    expect(field).toHaveValue("Plan B");
    // Replaced, not added: Back does not walk through the titles the page has had.
    expect(router.history.length).toBe(1);
  });

  it("does not pull back somebody who is on their way to another screen", async () => {
    holdClock();
    const served = serve();
    const { router, queryClient } = await open(addressOf(plan.node, "an-older-title"), served);
    await titleField();
    // The next screen takes its time: who is signed in is asked again, and the answer is slow.
    const answer = deferred();
    served.api.mock({
      "GET /api/session": async () => {
        await answer.promise;
        return signedIn();
      },
      [`GET ${W}/trash`]: () => ({ pages: [], next: null }),
    });
    await queryClient.invalidateQueries({ queryKey: keys.session, refetchType: "none" });
    const going = router.navigate({ to: "/w/$slug/trash", params: { slug: "family" } });
    // Longer than the address waits for a title to rest.
    await passes(1300);
    answer.resolve();
    await going;
    expect(await screen.findByRole("heading", { level: 1, name: "Trash" })).toBeInTheDocument();
    expect(router.state.location.pathname).toBe("/w/family/trash");
  });
});
