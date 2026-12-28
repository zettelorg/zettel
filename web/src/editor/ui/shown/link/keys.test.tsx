import { screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { caretAt, closePagesAfterEach, press } from "../../testing";
import { holdsBlocks } from "../../select/blockSelection";
import { fakeLinks, FOUND, line, linkLine, openLinks, preview, TRIP, VIDEO } from "./testing";

closePagesAfterEach();

describe("the keyboard and a link that is shown as something else", () => {
  it("goes to the button that asks for the frame, then to the room of the frame, and back to the text", async () => {
    const { links } = fakeLinks();
    const page = openLinks(linkLine("e", "embed", VIDEO), links);
    caretAt(page, [1, 3]);
    expect(press(page, "Mod-Enter")).toBe(true);
    const ask = screen.getByRole("button", { name: "Show the video" });
    expect(ask).toHaveFocus();
    await userEvent.keyboard("{Enter}");
    // The frame gets the keyboard from the reader alone: the Tab key leads into it from its room.
    const room = screen.getByRole("group", { name: "Vimeo: vimeo.com/76979871" });
    expect(room).toContainElement(document.querySelector("iframe"));
    expect(room).toHaveFocus();
    // The page takes the keyboard back, and the same key leads to the room that is there now.
    page.editor.view.focus();
    expect(press(page, "Mod-Enter")).toBe(true);
    expect(room).toHaveFocus();
    // Escape in a button of ours leads back to the text, with the block chosen as a whole.
    screen.getByRole("button", { name: "Vimeo actions" }).focus();
    await userEvent.keyboard("{Escape}");
    expect(page.editor.view.hasFocus()).toBe(true);
    expect(holdsBlocks(page.editor.state)).toBe(true);
    expect(page.editor.state.selection.$from.index(0)).toBe(1);
  });

  it("goes to the card of a preview, which is the link", () => {
    const { links } = fakeLinks([preview(TRIP, "ready", FOUND)]);
    const page = openLinks(linkLine("p", "link_preview", TRIP), links);
    caretAt(page, [1, 0]);
    expect(press(page, "Mod-Enter")).toBe(true);
    expect(document.activeElement).toHaveAttribute("href", TRIP);
    expect(document.activeElement).toHaveClass("link-card");
  });

  it("is left to the other keys of the text where no link is shown", () => {
    const { links } = fakeLinks();
    const page = openLinks(line("l", "a line"), links);
    caretAt(page, [1, 2]);
    press(page, "Mod-Enter");
    expect(page.editor.view.hasFocus()).toBe(true);
    // Two blocks at once are no block to go into.
    const two = openLinks(linkLine("e", "embed", VIDEO), fakeLinks().links, 200);
    caretAt(two, [0, 1], [1, 2]);
    const ask = screen.getByRole("button", { name: "Show the video" });
    press(two, "Mod-Enter");
    expect(ask).not.toHaveFocus();
    expect(two.editor.view.hasFocus()).toBe(true);
  });
});
