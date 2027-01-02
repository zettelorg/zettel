import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { caret, caretAt, closePagesAfterEach, openPairOn, openStored, press } from "../../testing";
import { storedPage } from "../../../fuzz/seed";
import { EMBEDS_OFF, NOT_A_KIND, UNREACHABLE } from "../embed/EmbedBlock";
import { tells } from "@/ui/shown/embed/frame";
import { PREVIEWS_OFF, SAID, STATUS } from "./PreviewBlock";
import {
  blockOf,
  fakeLinks,
  FOUND,
  FRAME,
  line,
  linkLine,
  openLinks,
  preview,
  TRIP,
  VIDEO,
} from "./testing";

closePagesAfterEach();

/** The card of the block. The line below it holds the same link, and is not to be seen then. */
const card = (): HTMLElement => {
  const found = document.querySelector<HTMLElement>("a.link-card");
  if (found === null) throw new Error("There is no card");
  return found;
};
const frames = () => [...document.querySelectorAll("iframe")];
const isDrawn = (block: HTMLElement) => block.querySelector(".blk-link-drawn") !== null;
/** Whether the line that holds the link is to be seen: it is, unless something else shows the link. */
const isLineClosed = (block: HTMLElement) =>
  isDrawn(block) && block.hasAttribute("data-line-closed");
const choose = async (menu: string, item: string) => {
  await userEvent.click(screen.getByRole("button", { name: `${menu} actions` }));
  await userEvent.click(await screen.findByRole("menuitem", { name: item }));
};
const kindOf = (page: {
  editor: { state: { doc: { child: (at: number) => { attrs: Record<string, unknown> } } } };
}) => page.editor.state.doc.child(1).attrs["kind"];

describe("a link preview", () => {
  it("is a card with what the server found, and a link that opens in a tab of its own", () => {
    const { links } = fakeLinks([preview(TRIP, "ready", FOUND)]);
    const page = openLinks(linkLine("p", "link_preview", TRIP), links);
    const link = card();
    expect(link).toHaveAttribute("href", TRIP);
    expect(link).toHaveAttribute("target", "_blank");
    expect(link).toHaveAttribute("rel", "noopener noreferrer");
    expect(within(link).getByText("A trip to the coast")).toBeVisible();
    expect(within(link).getByText("Three days by the sea, and what to bring.")).toBeVisible();
    // The host without its `www.`, and with it for whoever points at it.
    expect(within(link).getByText("example.org")).toBeVisible();
    expect(within(link).getByTitle("www.example.org")).toBeVisible();
    // The picture is a file of this server.
    expect(link.querySelector("img")).toHaveAttribute("src", `/files/${FOUND.picture}`);
    // Words of ours, which do not decide the side that the line of the block begins on.
    expect(screen.getByText("Link preview").closest(".blk-link")).toHaveAttribute("dir", "ltr");
    expect(isLineClosed(blockOf(page))).toBe(true);
    expect(frames()).toEqual([]);
  });

  it("says in words what is so while nothing is known, and stays a link that works", async () => {
    const { links, asked, tries, knows } = fakeLinks();
    openLinks(linkLine("p", "link_preview", TRIP), links);
    expect(screen.getByText(SAID.none)).toBeVisible();
    expect(card()).toHaveAttribute("href", TRIP);
    expect(within(card()).getByText("example.org/trip")).toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: "Fetch preview" }));
    expect(asked.fetched).toEqual([TRIP]);
    act(() => tries.set(new Map([[TRIP, { is: "asking" }]])));
    expect(screen.getByText(STATUS.asking)).toBeVisible();
    expect(screen.queryByRole("button", { name: "Fetch preview" })).not.toBeInTheDocument();
    act(() => {
      tries.set(new Map());
      knows([preview(TRIP, "waiting", null)]);
    });
    expect(screen.getByText(STATUS.waiting)).toBeVisible();
    expect(card()).toHaveAttribute("href", TRIP);
    act(() => knows([preview(TRIP, "failed", null)]));
    expect(screen.getByText(SAID.failed)).toBeVisible();
    expect(card()).toHaveAttribute("href", TRIP);
    await userEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(asked.fetched).toEqual([TRIP, TRIP]);
    // What was found before stays when a later try fails.
    act(() => knows([preview(TRIP, "failed", FOUND)]));
    expect(screen.getByText(SAID.again)).toBeVisible();
    expect(within(card()).getByText("A trip to the coast")).toBeVisible();
  });

  it("says what the server refused it with", () => {
    const { links, tries } = fakeLinks();
    openLinks(linkLine("p", "link_preview", TRIP), links);
    const words = "Too many previews were asked for. Try again in a moment.";
    act(() => tries.set(new Map([[TRIP, { is: "refused", words, over: null }]])));
    expect(screen.getByText(words)).toBeVisible();
    expect(card()).toHaveAttribute("href", TRIP);
  });

  it("is its link where the server shows no previews, and says so", () => {
    const { links } = fakeLinks([preview(TRIP, "ready", FOUND)], { link_previews: "off" });
    const page = openLinks(linkLine("p", "link_preview", TRIP), links);
    expect(screen.getByText(PREVIEWS_OFF)).toBeVisible();
    expect(isDrawn(blockOf(page))).toBe(false);
    expect(isLineClosed(blockOf(page))).toBe(false);
    expect(blockOf(page).querySelector(".blk-text a")).toHaveAttribute("href", TRIP);
    expect(screen.queryByText("A trip to the coast")).not.toBeInTheDocument();
  });

  it("says when the server did not answer, and asks again", async () => {
    const { links, previews, asked } = fakeLinks();
    openLinks(linkLine("p", "link_preview", TRIP), links);
    act(() => previews.set({ is: "failed" }));
    expect(screen.getByText(SAID.unreachable)).toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(asked.again).toBe(1);
    act(() => previews.set({ is: "loading" }));
    expect(screen.getByText(STATUS.loading)).toBeVisible();
    expect(card()).toHaveAttribute("href", TRIP);
  });

  it("offers nothing that changes the page to somebody who may only read it", async () => {
    const { links } = fakeLinks();
    const page = openLinks(linkLine("p", "link_preview", TRIP), links);
    act(() => page.editor.setEditable(false));
    expect(screen.getByText(SAID.none)).toBeVisible();
    expect(screen.queryByRole("button", { name: "Fetch preview" })).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Link preview actions" }));
    const items = (await screen.findAllByRole("menuitem")).map((item) => item.textContent);
    expect(items).toEqual(["Open link"]);
  });

  it("offers no other kind to somebody who may only read, for a link that could be shown so", async () => {
    const page = openLinks(linkLine("p", "link_preview", VIDEO), fakeLinks().links);
    await userEvent.click(screen.getByRole("button", { name: "Link preview actions" }));
    expect(await screen.findByRole("menuitem", { name: "Show as embed" })).toBeVisible();
    await userEvent.keyboard("{Escape}");
    act(() => page.editor.setEditable(false));
    await userEvent.click(screen.getByRole("button", { name: "Link preview actions" }));
    const items = (await screen.findAllByRole("menuitem")).map((item) => item.textContent);
    expect(items).toEqual(["Open link"]);
  });

  it("is a line of text again when it is more than its link, and for whoever knows no such kind", () => {
    const { links } = fakeLinks([preview(TRIP, "ready", FOUND)]);
    const page = openLinks(linkLine("p", "link_preview", TRIP), links);
    caretAt(page, [1, TRIP.length]);
    act(() => {
      page.editor.commands.insertContent(" and more");
    });
    expect(isDrawn(blockOf(page))).toBe(false);
    expect(blockOf(page)).not.toHaveAttribute("data-shows");
    expect(blockOf(page).textContent).toBe(`${TRIP} and more`);
    expect(kindOf(page)).toBe("link_preview");
  });
});

describe("an embed", () => {
  it("loads nothing of the other site until its reader asks, and says what asking tells it", async () => {
    const { links } = fakeLinks([preview(VIDEO, "ready", FOUND)]);
    const page = openLinks(linkLine("e", "embed", VIDEO), links);
    expect(frames()).toEqual([]);
    expect(screen.getByText("Vimeo")).toBeVisible();
    expect(screen.getByText("vimeo.com/76979871")).toBeVisible();
    expect(screen.getByText(tells("vimeo"))).toBeVisible();
    expect(tells("vimeo")).toContain("player.vimeo.com");
    expect(tells("vimeo")).toContain("your internet address");
    // The picture is the one that this server has.
    expect(blockOf(page).querySelector("img")).toHaveAttribute("src", `/files/${FOUND.picture}`);
    await userEvent.click(screen.getByRole("button", { name: "Show the video" }));
    const [frame] = frames();
    expect(frame).toHaveAttribute("src", FRAME);
    expect(frame).toHaveAttribute("referrerpolicy", "no-referrer");
    expect(frame).toHaveAttribute("allow", "fullscreen; encrypted-media");
    expect(frame).toHaveAttribute("loading", "lazy");
    expect(frame).toHaveAttribute("title", "Vimeo: vimeo.com/76979871");
    // Our line stays above it, and the picture is gone with the question.
    expect(screen.getByText("Vimeo")).toBeVisible();
    expect(screen.getByText("vimeo.com/76979871")).toBeVisible();
    expect(blockOf(page).querySelector("img")).toBeNull();
    await choose("Vimeo", "Stop showing the video");
    expect(frames()).toEqual([]);
    expect(screen.getByRole("button", { name: "Show the video" })).toBeVisible();
  });

  it("tells YouTube the address of the server, without which it plays nothing", async () => {
    const { links } = fakeLinks();
    openLinks(linkLine("e", "embed", "https://youtu.be/aqz-KE-bpKQ?t=90"), links);
    await userEvent.click(screen.getByRole("button", { name: "Show the video" }));
    const [frame] = frames();
    expect(frame).toHaveAttribute(
      "src",
      "https://www.youtube-nocookie.com/embed/aqz-KE-bpKQ?start=90",
    );
    expect(frame).toHaveAttribute("referrerpolicy", "origin");
    expect(frame).toHaveAttribute("allow", "fullscreen");
  });

  it("gives a map nothing beyond its frame", async () => {
    const { links } = fakeLinks();
    openLinks(
      linkLine("e", "embed", "https://www.openstreetmap.org/#map=15/52.3702/4.8952"),
      links,
    );
    await userEvent.click(screen.getByRole("button", { name: "Show the map" }));
    const [frame] = frames();
    expect(frame?.getAttribute("src")).toMatch(
      /^https:\/\/www\.openstreetmap\.org\/export\/embed\.html\?bbox=/,
    );
    expect(frame).not.toHaveAttribute("allow");
  });

  it("is asked for by each reader, on each visit of the page, and is not in the document", async () => {
    const { links } = fakeLinks();
    const stored = storedPage([line("above", "above"), linkLine("e", "embed", VIDEO)]);
    const first = openStored(stored, { clientId: 100, ui: [{ links }] });
    const second = openStored(stored, { clientId: 200, ui: [{ links }] });
    let writes = 0;
    first.doc.on("update", () => writes++);
    const [mine] = screen.getAllByRole("button", { name: "Show the video" });
    if (mine) await userEvent.click(mine);
    expect(frames()).toHaveLength(1);
    expect(first.editor.view.dom.querySelector("iframe")).not.toBeNull();
    expect(second.editor.view.dom.querySelector("iframe")).toBeNull();
    expect(writes).toBe(0);
    // The same page, opened again: nothing was kept.
    const again = openStored(stored, { clientId: 300, ui: [{ links }] });
    expect(again.editor.view.dom.querySelector("iframe")).toBeNull();
    expect(window.localStorage).toHaveLength(0);
    expect(window.sessionStorage).toHaveLength(0);
  });

  it("is its link where the server shows no embeds, and for a link that no site of ours has", () => {
    const off = fakeLinks([], { embeds: "off" });
    const page = openLinks(linkLine("e", "embed", VIDEO), off.links);
    expect(screen.getByText(EMBEDS_OFF)).toBeVisible();
    expect(isDrawn(blockOf(page))).toBe(false);
    expect(blockOf(page).querySelector(".blk-text a")).toHaveAttribute("href", VIDEO);
    expect(screen.queryByRole("button", { name: /^Show the/ })).not.toBeInTheDocument();
    const { links } = fakeLinks();
    const other = openLinks(linkLine("e", "embed", TRIP), links, 200);
    expect(within(blockOf(other)).getByText(NOT_A_KIND)).toBeVisible();
    expect(isDrawn(blockOf(other))).toBe(false);
    expect(frames()).toEqual([]);
  });

  it("cannot be asked for before the server has said that it shows embeds", async () => {
    const { links, offers, asked } = fakeLinks();
    act(() => offers.set({ is: "loading" }));
    openLinks(linkLine("e", "embed", VIDEO), links);
    const button = screen.getByRole("button", { name: "Show the video" });
    expect(button).toHaveAttribute("aria-disabled", "true");
    await userEvent.click(button);
    expect(frames()).toEqual([]);
    act(() => offers.set({ is: "failed" }));
    expect(screen.getByText(UNREACHABLE)).toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(asked.again).toBe(1);
    expect(frames()).toEqual([]);
  });
});

describe("a line that is one link", () => {
  const bubble = () => screen.findByRole("toolbar", { name: "Link" });

  it("becomes a preview or an embed by the bar under it, which asks the server", async () => {
    const { links, asked } = fakeLinks();
    const page = openLinks(linkLine("l", "paragraph", VIDEO), links);
    caretAt(page, [1, 4]);
    const bar = await bubble();
    await userEvent.click(within(bar).getByRole("button", { name: "Show as preview" }));
    expect(kindOf(page)).toBe("link_preview");
    expect(asked.fetched).toEqual([VIDEO]);
    expect(blockOf(page).textContent).toContain(VIDEO);
    // The line is to be seen while the caret is in it.
    expect(isDrawn(blockOf(page))).toBe(true);
    expect(isLineClosed(blockOf(page))).toBe(false);
    await userEvent.click(within(await bubble()).getByRole("button", { name: "Show as embed" }));
    expect(kindOf(page)).toBe("embed");
    expect(within(await bubble()).queryByRole("button", { name: "Show as embed" })).toBeNull();
    caretAt(page, [0, 0]);
    expect(isLineClosed(blockOf(page))).toBe(true);
  });

  it("knows what the server has of the links before a press under a line could ask about one", async () => {
    const { links, asked } = fakeLinks([preview(VIDEO, "ready", FOUND)]);
    // A page asks the server for the previews of its links when somebody follows them, and not before.
    let followers = 0;
    const previews: typeof links.previews = {
      get: links.previews.get,
      subscribe: (heard) => {
        followers += 1;
        return links.previews.subscribe(heard);
      },
    };
    const page = openLinks(linkLine("l", "paragraph", VIDEO), { ...links, previews });
    caretAt(page, [1, 4]);
    const bar = await bubble();
    expect(followers).toBeGreaterThan(0);
    await userEvent.click(within(bar).getByRole("button", { name: "Show as preview" }));
    expect(kindOf(page)).toBe("link_preview");
    expect(asked.fetched).toEqual([]);
  });

  it("is offered only what the server shows, and what its site can be shown as", async () => {
    const { links } = fakeLinks([], { link_previews: "off" });
    const page = openLinks(linkLine("l", "paragraph", TRIP), links);
    caretAt(page, [1, 4]);
    const bar = await bubble();
    expect(within(bar).getByRole("button", { name: "Open link" })).toBeVisible();
    expect(within(bar).queryByRole("button", { name: /^Show as/ })).toBeNull();
  });

  it("is offered nothing when it is more than the link", async () => {
    const { links } = fakeLinks();
    const page = openLinks(linkLine("l", "paragraph", VIDEO), links);
    caretAt(page, [1, VIDEO.length]);
    act(() => {
      page.editor.commands.insertContent(" and more");
    });
    caretAt(page, [1, 4]);
    expect(within(await bubble()).queryByRole("button", { name: /^Show as/ })).toBeNull();
  });

  it("is shown as a link again from the menu, with the caret in it", async () => {
    const { links } = fakeLinks([preview(TRIP, "ready", FOUND)]);
    const page = openLinks(linkLine("p", "link_preview", TRIP), links);
    await choose("Link preview", "Edit link");
    await waitFor(() => expect(caret(page)).toEqual([1, TRIP.length]));
    expect(isLineClosed(blockOf(page))).toBe(false);
    expect(kindOf(page)).toBe("link_preview");
    await choose("Link preview", "Show as link");
    expect(kindOf(page)).toBe("paragraph");
    expect(isDrawn(blockOf(page))).toBe(false);
    await waitFor(() => expect(caret(page)).toEqual([1, TRIP.length]));
    expect(page.editor.view.hasFocus()).toBe(true);
  });

  it("is one block of one kind after two people turned it into something at once", async () => {
    const { links } = fakeLinks();
    const stored = storedPage([line("above", "above"), linkLine("l", "paragraph", VIDEO)]);
    const { a, b, sync } = openPairOn(stored, [{ links }]);
    for (const [page, show] of [
      [a, "Show as preview"],
      [b, "Show as embed"],
    ] as const) {
      caretAt(page, [1, 4]);
      await userEvent.click(within(await bubble()).getByRole("button", { name: show }));
    }
    expect([kindOf(a), kindOf(b)]).toEqual(["link_preview", "embed"]);
    sync();
    // The kind is one attribute, and the later change of it stands for both. Nothing was added.
    expect(kindOf(a)).toBe(kindOf(b));
    for (const { editor } of [a, b]) {
      expect(editor.state.doc.childCount).toBe(2);
      expect(editor.state.doc.child(1).textContent).toBe(VIDEO);
      expect(editor.state.doc.child(1).attrs["id"]).toBe("l");
    }
  });

  it("goes back to a paragraph with Backspace at its start, and Enter goes on with a paragraph", () => {
    const { links } = fakeLinks();
    const page = openLinks(linkLine("p", "link_preview", TRIP), links);
    caretAt(page, [1, TRIP.length]);
    expect(press(page, "Enter")).toBe(true);
    expect(page.editor.state.doc.child(2).attrs["kind"]).toBe("paragraph");
    caretAt(page, [1, 0]);
    expect(press(page, "Backspace")).toBe(true);
    expect(kindOf(page)).toBe("paragraph");
    expect(page.editor.state.doc.child(1).textContent).toBe(TRIP);
  });
});
