import { act, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { caretAt, closePagesAfterEach, press, typeText } from "../../testing";
import { offersKind } from "./offered";
import { fakeLinks, openLinks } from "./testing";

/** A line with nothing in it. */
const empty = { type: "textBlock", attrs: { id: "l" } };

closePagesAfterEach();

const labels = () =>
  within(screen.getByRole("listbox", { name: "Blocks" }))
    .getAllByRole("option")
    .map((option) => option.querySelector("span.block")?.textContent);

describe("the menu of blocks", () => {
  it("offers a kind that shows a link only where the server has said that it shows it", () => {
    const { links, offers } = fakeLinks([], { embeds: "off" });
    const offered = offersKind(links);
    expect(["paragraph", "heading", "link_preview", "embed"].map(offered)).toEqual([
      ...[true, true],
      ...[true, false],
    ]);
    // Nothing that the server may not show is offered while it has not answered, or without a server.
    for (const unknown of [{ is: "loading" }, { is: "failed" }] as const) {
      act(() => offers.set(unknown));
      expect(["paragraph", "link_preview", "embed"].map(offered)).toEqual([true, false, false]);
    }
    expect(["paragraph", "link_preview", "embed"].map(offersKind(null))).toEqual([
      true,
      ...[false, false],
    ]);
  });

  it("has a link preview and an embed, which begin as an empty line that asks for a link", () => {
    const { links, asked } = fakeLinks();
    const page = openLinks(empty, links);
    caretAt(page, [1, 0]);
    typeText(page, "/link pre");
    expect(labels()).toEqual(["Link preview"]);
    press(page, "Enter");
    expect(page.editor.state.doc.child(1).attrs["kind"]).toBe("link_preview");
    expect(page.editor.state.doc.child(1).textContent).toBe("");
    // Nothing is fetched for a line that has no link yet.
    expect(asked.fetched).toEqual([]);
    typeText(page, "/embed");
    expect(labels()[0]).toBe("Embed");
  });

  it("has neither where the server shows neither", () => {
    const { links } = fakeLinks([], { link_previews: "off", embeds: "off" });
    const first = openLinks(empty, links);
    caretAt(first, [1, 0]);
    typeText(first, "/link pre");
    expect(screen.queryByRole("option", { name: /Link preview/ })).toBeNull();
    press(first, "Escape");
    const second = openLinks(empty, links, 200);
    caretAt(second, [1, 0]);
    typeText(second, "/embed");
    // Another block is found by the word, so the menu is there.
    expect(labels()).toEqual(["HTML"]);
  });
});
