import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { slowFormat, stopIdling } from "../format/testing";
import { caretAt, closePagesAfterEach, openPage, press, shown } from "../testing";
import { UNFETCHED } from "./Handle";
import { grip, hover, item } from "./testing";

// After the pages of the test are closed, which give back what they asked of the browser.
afterEach(() => {
  vi.unstubAllGlobals();
});
closePagesAfterEach();
beforeEach(() => {
  stopIdling();
});

/** A page whose menu entries come when the test says so. */
function openEarly(lines: readonly string[]) {
  const slow = slowFormat();
  return { slow, page: openPage(lines, { ui: [{ loadFormat: slow.load }] }) };
}

const entries = () => within(screen.getByRole("menu")).getAllByRole("menuitem");

describe("the menu of a block, opened before its entries are fetched", () => {
  it("asks for them at once, and shows them in the same menu when they have come", async () => {
    const { slow, page } = openEarly(["a", "bravo"]);
    caretAt(page, [1, 2]);
    await hover(page, 1);
    // A handle that only stands at a block asks for nothing.
    expect(slow.load).not.toHaveBeenCalled();
    await userEvent.click(grip());
    const menu = await screen.findByRole("menu");
    expect(slow.load).toHaveBeenCalledTimes(1);
    expect(entries().map((entry) => entry.textContent)).toEqual(["Loading…"]);
    await slow.arrive();
    expect(screen.getByRole("menu")).toBe(menu);
    await userEvent.click(await item("Duplicate"));
    expect(shown(page)).toEqual(["a", "bravo", "bravo"]);
  });

  it("does the same for the menu that its key opens", async () => {
    const { slow, page } = openEarly(["second line here"]);
    caretAt(page, [0, 16]);
    expect(press(page, "Mod-/")).toBe(true);
    await screen.findByRole("menu");
    expect(slow.load).toHaveBeenCalledTimes(1);
    await slow.arrive();
    await userEvent.click(await item("Turn into"));
    await userEvent.click(await item("Quote"));
    expect(shown(page)).toEqual(["quote:second line here"]);
  });

  it("says that they could not be fetched, and asks once more when it is opened again", async () => {
    const { slow, page } = openEarly(["a", "bravo"]);
    await hover(page, 1);
    await userEvent.click(grip());
    await screen.findByRole("menu");
    await slow.fail();
    expect(entries().map((entry) => entry.textContent)).toEqual([UNFETCHED]);
    expect(entries()[0]).toHaveAttribute("aria-disabled", "true");
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("menu")).toBeNull();
    expect(slow.load).toHaveBeenCalledTimes(1);
    await userEvent.click(grip());
    await screen.findByRole("menu");
    expect(slow.load).toHaveBeenCalledTimes(2);
    await slow.arrive();
    await userEvent.click(await item("Delete"));
    expect(shown(page)).toEqual(["a"]);
  });
});
