import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { Page } from "@/api/types";
import { testId } from "@/test/ids";
import { holdClosing, holdTurns, turnOrders, type Turn } from "@/test/turns";

import { aNode } from "./testing";
import { aPage, openTree, P, row } from "./view-testing";

// Engineering: Plan (1); Notes (4); Recipes (6).
const family = [
  aNode(1, { title: "Plan" }),
  aNode(4, { title: "Notes" }),
  aNode(6, { title: "Recipes" }),
];

/** Opens the menu of "Notes" and waits until it has focus, as it has when somebody sees it. */
async function openMenu(entry: RegExp) {
  const app = await openTree({
    pages: family,
    more: { [`PATCH ${P}/{page_id}`]: (): Page => aPage(aNode(4, { title: "Minutes" })) },
  });
  act(() => row("Notes").focus());
  fireEvent.contextMenu(row("Notes"));
  const menu = await screen.findByRole("menu");
  await waitFor(() => expect(menu.contains(document.activeElement)).toBe(true));
  return { ...app, item: screen.getByRole("menuitem", { name: entry }) };
}

/**
 * Chooses the entry, and then lets a frame and a timer come in this order before anything of
 * them is drawn: the slowest a browser can be. The menu is still fading meanwhile.
 */
async function chooseSlowly(entry: RegExp, order: readonly Turn[]) {
  const app = await openMenu(entry);
  const closed = holdClosing();
  const turns = holdTurns();
  await act(async () => {
    fireEvent.click(app.item);
    await Promise.resolve();
  });
  await act(async () => {
    for (const turn of order) turns.run(turn);
    await Promise.resolve();
  });
  return { ...app, turns, closed };
}

const titleField = () => screen.getByRole("textbox", { name: "Title of the page" });
const menuIsGone = () => waitFor(() => expect(screen.queryByRole("menu")).not.toBeInTheDocument());

describe("what an entry of a row's menu gives focus to", () => {
  it("is the title field after “Rename”, which then renames the page", async () => {
    const { user, api, item } = await openMenu(/^Rename/);
    await user.click(item);
    expect(titleField()).toHaveFocus();
    await menuIsGone();
    expect(titleField()).toHaveFocus();

    await user.keyboard("Minutes{Enter}");
    expect(api.calls(`PATCH ${P}/{page_id}`)[0]).toMatchObject({
      path: { page_id: testId("PageId", 4) },
      body: { edit: "set_title", title: "Minutes" },
    });
    await waitFor(() => expect(row("Minutes")).toHaveFocus());
  });

  it.each(turnOrders)(
    "is the title field after “Rename” while the menu fades, when a %s comes before a %s",
    async (...order) => {
      const { turns, closed } = await chooseSlowly(/^Rename/, order);
      expect(titleField()).toHaveFocus();

      await closed();
      act(() => turns.release());
      await menuIsGone();
      expect(titleField()).toHaveFocus();
      expect(titleField()).toHaveValue("Notes");
    },
  );

  it.each(turnOrders)(
    "is the dialog after “Move to…” while the menu fades, when a %s comes before a %s",
    async (...order) => {
      const { turns, closed } = await chooseSlowly(/^Move to…/, order);
      await closed();
      act(() => turns.release());
      await menuIsGone();
      const dialog = await screen.findByRole("dialog", { name: "Move “Notes” to" });
      await waitFor(() => expect(dialog.contains(document.activeElement)).toBe(true));
    },
  );

  it.each(turnOrders)(
    "is the row again after an entry that opens nothing, when a %s comes before a %s",
    async (...order) => {
      Object.defineProperty(navigator, "clipboard", {
        configurable: true,
        value: { writeText: () => Promise.resolve() },
      });
      const { turns, closed } = await chooseSlowly(/^Copy link/, order);
      await closed();
      act(() => turns.release());
      await menuIsGone();
      await waitFor(() => expect(row("Notes")).toHaveFocus());
    },
  );

  it("is the row again when the menu is closed without choosing, while it fades", async () => {
    const { user } = await openMenu(/^Rename/);
    const closed = holdClosing();
    await user.keyboard("{Escape}");
    await waitFor(() => expect(row("Notes")).toHaveFocus());
    await closed();
    await menuIsGone();
    expect(row("Notes")).toHaveFocus();
  });

  it("is the button on the row again, when the menu was opened with it", async () => {
    const { user } = await openTree({ pages: family });
    act(() => row("Notes").focus());
    const more = within(row("Notes")).getByRole("button", { name: "More for Notes" });
    await user.click(more);
    await screen.findByRole("menu");
    const closed = holdClosing();
    await user.keyboard("{Escape}");
    expect(more).toHaveFocus();
    await closed();
    await menuIsGone();
    expect(more).toHaveFocus();
  });
});
