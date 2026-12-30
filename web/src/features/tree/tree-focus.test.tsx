import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { testId } from "@/test/ids";
import { atTop, pageInTrash } from "@/test/pages";

import { aChild, aNode, manyNodes } from "./testing";
import { aPage, mine, openTree, P, row, rowNames, showRows } from "./view-testing";

const page = (n: number) => testId("PageId", n);

// Engineering: Plan (1) > Budget (2); Notes (4); Recipes (6). Private: Diary (5).
const family = [
  aNode(1, { title: "Plan" }),
  aChild(2, 1, { title: "Budget" }),
  aNode(4, { title: "Notes" }),
  aNode(6, { title: "Recipes" }),
  aNode(5, { title: "Diary", ...atTop(mine.id) }),
];

const focused = () => document.activeElement?.getAttribute("aria-label");

describe("where focus goes in the tree", () => {
  it("is the nearest row when somebody takes the focused page away, however far down it is", async () => {
    const { say, tree } = await openTree({ pages: manyNodes(300, 300) });
    showRows(tree, 20);
    act(() => row("Page 3").focus());
    act(() => tree.parentElement?.scrollTo({ top: 110 * 30 }));
    const down = screen.getByRole("treeitem", { name: "Page 117" });
    act(() => down.focus());
    act(() => say({ type: "pages_removed", page_ids: [page(117)] }));
    expect(focused()).toBe("Page 118");
    expect(screen.getByRole("treeitem", { name: "Page 118" })).toHaveAttribute("tabindex", "0");
  });

  it("is the row before when the last row is taken away", async () => {
    const { say } = await openTree({ pages: family });
    act(() => row("Diary").focus());
    act(() => say({ type: "pages_removed", page_ids: [page(5)] }));
    expect(focused()).toBe("Private");
  });

  it("stays in the tree after a page was moved to the trash from its menu", async () => {
    const { user } = await openTree({
      pages: family,
      more: { [`POST ${P}/{page_id}/trash`]: ({ path }) => pageInTrash(path.page_id) },
    });
    act(() => row("Notes").focus());
    fireEvent.contextMenu(row("Notes"));
    await user.click(await screen.findByRole("menuitem", { name: "Move to trash" }));
    await waitFor(() => expect(rowNames()).not.toContain("Notes"));
    await waitFor(() => expect(focused()).toBe("Recipes"));
  });

  it("returns to the row when its menu is closed without choosing", async () => {
    const { user } = await openTree({ pages: family });
    act(() => row("Notes").focus());
    fireEvent.contextMenu(row("Notes"));
    await screen.findByRole("menu");
    await user.keyboard("{Escape}");
    await waitFor(() => expect(focused()).toBe("Notes"));
  });

  it("follows a page that “Move to…” put into a closed page, which opens", async () => {
    const { user } = await openTree({
      pages: family,
      more: { [`POST ${P}/{page_id}/move`]: () => aPage(aChild(4, 1, { title: "Notes" })) },
    });
    fireEvent.contextMenu(row("Notes"));
    await user.click(await screen.findByRole("menuitem", { name: "Move to…" }));
    const places = await screen.findByRole("tree", { name: "Where to" });
    await user.click(within(places).getByRole("treeitem", { name: "Plan" }));
    await waitFor(() => expect(focused()).toBe("Notes"));
    expect(row("Plan")).toHaveAttribute("aria-expanded", "true");
    expect(row("Notes")).toHaveAttribute("aria-level", "3");
  });

  it("returns to the row when “Move to…” is closed without choosing", async () => {
    const { user } = await openTree({ pages: family });
    fireEvent.contextMenu(row("Notes"));
    await user.click(await screen.findByRole("menuitem", { name: "Move to…" }));
    await screen.findByRole("tree", { name: "Where to" });
    await user.keyboard("{Escape}");
    await waitFor(() => expect(focused()).toBe("Notes"));
  });

  it("stays on a page that Alt and the right arrow put into a closed page, which opens", async () => {
    const { user } = await openTree({
      pages: family,
      more: { [`POST ${P}/{page_id}/move`]: () => aPage(aChild(4, 1, { title: "Notes" })) },
    });
    act(() => row("Notes").focus());
    await user.keyboard("{Alt>}{ArrowRight}{/Alt}");
    expect(row("Plan")).toHaveAttribute("aria-expanded", "true");
    expect(row("Notes")).toHaveAttribute("aria-level", "3");
    expect(focused()).toBe("Notes");
    await waitFor(() => expect(row("Notes")).not.toHaveAttribute("aria-busy"));
    expect(focused()).toBe("Notes");
  });

  it("lets the arrow keys go on when focus fell on the tree itself, as after a right click", async () => {
    const { user, tree } = await openTree({ pages: family });
    act(() => row("Notes").focus());
    act(() => tree.focus());
    await user.keyboard("{ArrowDown}");
    expect(focused()).toBe("Recipes");
  });

  it("goes to a page that is closed over the row that had focus", async () => {
    const { user } = await openTree({ pages: family });
    act(() => row("Plan").focus());
    await user.keyboard("{ArrowRight}{ArrowRight}");
    expect(focused()).toBe("Budget");
    const twisty = row("Plan").querySelector("button");
    if (twisty === null) throw new Error("no arrow on the row");
    await user.click(twisty);
    expect(rowNames()).not.toContain("Budget");
    expect(focused()).toBe("Plan");
  });
});
