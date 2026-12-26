import { screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { slowFormat, stopIdling } from "./format/testing";
import { grip, hover } from "./handle/testing";
import { closePagesAfterEach, openPage } from "./testing";

afterEach(() => {
  vi.unstubAllGlobals();
});
closePagesAfterEach();
beforeEach(() => {
  stopIdling();
});

const HINT = "Drag to move. Click for the menu.";

describe("the tooltip of a button of the editor", () => {
  it("is there when what draws tooltips was fetched before the button was drawn", async () => {
    const page = openPage(["a", "bravo"]);
    await hover(page, 1);
    await userEvent.hover(grip());
    expect(await screen.findByText(HINT)).toBeInTheDocument();
  });

  it("is left out while that has not come, and the button does what it does", async () => {
    const slow = slowFormat();
    const page = openPage(["a", "bravo"], { ui: [{ loadFormat: slow.load }] });
    await hover(page, 1);
    const button = grip();
    await userEvent.hover(button);
    // A handle that only stands at a block fetches nothing.
    expect(slow.load).not.toHaveBeenCalled();
    await userEvent.click(button);
    expect(await screen.findByRole("menu")).toBeInTheDocument();
    // What draws tooltips comes with the entries of the menu. The button stays the element it is.
    await slow.arrive();
    expect(grip()).toBe(button);
    expect(screen.queryByText(HINT)).not.toBeInTheDocument();
  });
});
