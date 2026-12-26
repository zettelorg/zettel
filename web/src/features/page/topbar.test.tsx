import { screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { Page } from "@/api/types";
import { NARROW_QUERY } from "@/lib/useMediaQuery";
import { setMediaQuery } from "@/test/dom";
import { testId } from "@/test/ids";
import { aPage, positions } from "@/test/sharing";
import { aWorkspace } from "@/test/people";

import { addressOf, budget, crumbs, open, plan, roadmap, serve, titleField } from "./testing";

/** "Q1" in "Budget", and "January" in that: five steps above it with the space. */
const q1 = aPage({
  id: testId("PageId", 12),
  title: "Q1",
  placement: { at: "child", parent_id: budget.node.id },
  position: positions[0],
});
const january = aPage({
  id: testId("PageId", 13),
  title: "January",
  placement: { at: "child", parent_id: q1.node.id },
  position: positions[0],
});
const deep = [roadmap, plan, budget, q1, january];

describe("the breadcrumbs of a page", () => {
  it("name the space, the pages above and the page, and lead to the pages", async () => {
    const { user, router } = await open(addressOf(budget.node), serve());
    await titleField();
    expect(crumbs()).toEqual(["General", "Roadmap", "Plan", "Budget"]);
    const nav = screen.getByRole("navigation", { name: "Breadcrumb" });
    expect(within(nav).getByText("Budget").closest("li")).toHaveAttribute("aria-current", "page");
    expect(within(nav).queryByRole("link", { name: "General" })).not.toBeInTheDocument();
    await user.click(within(nav).getByRole("link", { name: "Plan" }));
    expect(await screen.findByRole("heading", { level: 1, name: "Plan" })).toBeInTheDocument();
    expect(router.state.location.pathname).toBe(addressOf(plan.node, "plan"));
    expect(crumbs()).toEqual(["General", "Roadmap", "Plan"]);
  });

  it("fold the middle behind a button when the way is long", async () => {
    const { user } = await open(addressOf(january.node), serve({ pages: deep }));
    await titleField();
    expect(crumbs()).toEqual(["General", "", "Budget", "Q1", "January"]);
    await user.click(screen.getByRole("button", { name: "Pages above this one" }));
    const folded = await screen.findAllByRole("menuitem");
    expect(folded.map((item) => item.textContent)).toEqual(["Roadmap", "Plan"]);
    await user.click(screen.getByRole("menuitem", { name: "Plan" }));
    expect(await screen.findByRole("heading", { level: 1, name: "Plan" })).toBeInTheDocument();
  });

  it("show only the page on a narrow screen, with everything above it behind the button", async () => {
    setMediaQuery(NARROW_QUERY, true);
    const { user } = await open(addressOf(budget.node), serve());
    await titleField();
    expect(crumbs()).toEqual(["", "Budget"]);
    await user.click(screen.getByRole("button", { name: "Pages above this one" }));
    const folded = await screen.findAllByRole("menuitem");
    expect(folded.map((item) => item.textContent)).toEqual(["General", "Roadmap", "Plan"]);
    // A space has no screen of its own: it says where the page is, and leads nowhere.
    expect(folded[0]).toHaveAttribute("aria-disabled", "true");
  });

  it("start at the page itself when the reader may not know where it is", async () => {
    const shared: Page = {
      ...plan,
      node: { ...plan.node, placement: { at: "detached" }, position: null, level: "view" },
    };
    await open(addressOf(plan.node), serve({ pages: [shared] }));
    await screen.findByRole("heading", { level: 1, name: "Plan" });
    expect(crumbs()).toEqual(["Plan"]);
  });

  it("follow the title as it is renamed by somebody else", async () => {
    const served = serve();
    await open(addressOf(plan.node), served);
    await titleField();
    served.change({ ...plan, node: { ...plan.node, title: "Plan 2027" } });
    served.say({ type: "pages_changed", page_ids: [plan.node.id] });
    expect(await screen.findByRole("heading", { level: 1, name: "Plan 2027" })).toBeInTheDocument();
    expect(crumbs()).toEqual(["General", "Roadmap", "Plan 2027"]);
  });

  it("cut a long title at its end, whichever way its script runs", async () => {
    const arabic: Page = { ...plan, node: { ...plan.node, title: "ملاحظات الاجتماع الأسبوعي" } };
    await open(addressOf(plan.node), serve({ pages: [roadmap, arabic] }));
    await titleField();
    const nav = screen.getByRole("navigation", { name: "Breadcrumb" });
    const here = within(nav).getByText("ملاحظات الاجتماع الأسبوعي");
    // The direction of the text decides which end is cut, so it is set where the cutting is.
    expect(here).toHaveAttribute("dir", "auto");
    expect(here).toHaveClass("truncate");
    expect(within(nav).getByText("Roadmap")).toHaveAttribute("dir", "auto");
  });
});

describe("the top bar of a page", () => {
  it("offers to share the page, but not to a guest", async () => {
    await open(addressOf(plan.node), serve());
    await titleField();
    expect(screen.getByRole("button", { name: "Share" })).toBeInTheDocument();
  });

  it("offers a guest no sharing", async () => {
    const guest = { workspaces: [aWorkspace({ role: "guest" })] };
    await open(addressOf(plan.node), serve({ me: guest }));
    await titleField();
    expect(screen.queryByRole("button", { name: "Share" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Page actions" })).toBeInTheDocument();
  });
});
