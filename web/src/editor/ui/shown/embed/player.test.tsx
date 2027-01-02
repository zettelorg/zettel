import { act, fireEvent, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { hasTabs } from "@/lib/desktop";
import { EMBED_KINDS } from "@/lib/embeds/sites";
import { sandboxOf, type Served } from "@/ui/shown/embed/frame";
import { NO_TABS, TOOK_KEYBOARD } from "@/ui/shown/embed/Player";

import { caretAt, closePagesAfterEach, press } from "../../testing";
import {
  blockOf,
  fakeLinks,
  FOUND,
  FRAME,
  linkLine,
  openLinks,
  preview,
  VIDEO,
} from "../link/testing";

// The desktop app is around the page when a test says so: only `lib/desktop.ts` knows how it is asked.
vi.mock(import("@/lib/desktop"), async (real) => {
  const desktop = await real();
  return { ...desktop, hasTabs: vi.fn(desktop.hasTabs) };
});

closePagesAfterEach();
afterEach(() => {
  vi.unstubAllGlobals();
  vi.mocked(hasTabs).mockReturnValue(true);
});

const frames = () => [...document.querySelectorAll("iframe")];
/** The button of ours over the frame. It has no name for anybody while it is hidden. */
const shield = () => {
  const over = document.querySelector<HTMLElement>(".blk-embed-shield");
  if (over === null) throw new Error("There is no shield");
  return over;
};

/** A page with a video that its reader has asked for. */
async function shown(served: Served = "secure") {
  // The desktop app shows a server that it reached safely like any other.
  vi.stubGlobal("isSecureContext", served !== "plain");
  vi.mocked(hasTabs).mockReturnValue(served !== "app");
  const page = openLinks(linkLine("e", "embed", VIDEO), fakeLinks().links);
  await userEvent.click(screen.getByRole("button", { name: "Show the video" }));
  const [frame] = frames();
  if (frame === undefined) throw new Error("There is no frame");
  return { page, frame };
}

/**
 * The frame has the keyboard, as the page learns of it: the window loses it. Nothing tells a page
 * whether a press in the frame or a script of the frame did that.
 */
async function frameHasKeyboard(frame: HTMLIFrameElement) {
  await act(async () => {
    frame.focus();
    window.dispatchEvent(new Event("blur"));
    await Promise.resolve();
  });
}

describe("the keyboard and the player of another site", () => {
  it("is never given to the frame by the page: after the press it is in the room of the frame", async () => {
    const { frame } = await shown();
    expect(frame).not.toHaveFocus();
    expect(screen.getByRole("group", { name: "Vimeo: vimeo.com/76979871" })).toHaveFocus();
    // The press that asked for the player is the reader going into it: the next one is the player's.
    expect(shield()).not.toBeVisible();
    await frameHasKeyboard(frame);
    expect(frames()).toEqual([frame]);
  });

  it("says where the reader is on the room of the frame, for the ring that is drawn around it", async () => {
    const { page } = await shown();
    const room = screen.getByRole("group", { name: "Vimeo: vimeo.com/76979871" });
    expect(room).toHaveAttribute("data-reader", "inside");
    page.editor.view.focus();
    expect(room).toHaveAttribute("data-reader", "elsewhere");
    await userEvent.click(screen.getByRole("button", { name: "Use the video" }));
    expect(room).toHaveAttribute("data-reader", "inside");
  });

  it("closes a player that takes the keyboard while the reader is in the text, and gives it back", async () => {
    const { page, frame } = await shown();
    caretAt(page, [0, 2]);
    page.editor.view.focus();
    expect(shield()).toBeVisible();
    await frameHasKeyboard(frame);
    expect(frames()).toEqual([]);
    expect(page.editor.view.hasFocus()).toBe(true);
    expect(screen.getByText(TOOK_KEYBOARD)).toBeVisible();
    // It is a card that can be asked for again, and the reason goes with the next press.
    await userEvent.click(screen.getByRole("button", { name: "Show the video" }));
    expect(frames()).toHaveLength(1);
    expect(screen.queryByText(TOOK_KEYBOARD)).not.toBeInTheDocument();
  });

  it("takes a press on a player by a reader who was elsewhere as theirs: the next one is the player's", async () => {
    const { page, frame } = await shown();
    page.editor.view.focus();
    await userEvent.click(screen.getByRole("button", { name: "Use the video" }));
    expect(shield()).not.toBeVisible();
    expect(screen.getByRole("group", { name: "Vimeo: vimeo.com/76979871" })).toHaveFocus();
    await frameHasKeyboard(frame);
    expect(frames()).toEqual([frame]);
    // A press anywhere else on the page, and they are elsewhere again.
    await userEvent.click(screen.getByText("below"));
    expect(shield()).toBeVisible();
  });

  it("lets the Tab key lead into the frame, and no Tab that the text kept for itself", async () => {
    const { page, frame } = await shown();
    const menu = screen.getByRole("button", { name: "Vimeo actions" });
    menu.focus();
    fireEvent.keyDown(menu, { key: "Tab" });
    await frameHasKeyboard(frame);
    expect(frames()).toEqual([frame]);
    expect(shield()).not.toBeVisible();
    // In the text the Tab key arranges blocks and leads nowhere.
    caretAt(page, [2, 2]);
    page.editor.view.focus();
    expect(press(page, "Tab")).toBe(true);
    await frameHasKeyboard(frame);
    expect(frames()).toEqual([]);
  });

  it("takes the mouse over a player for nothing: it rests there while somebody types", async () => {
    const { page, frame } = await shown();
    page.editor.view.focus();
    await userEvent.hover(frame);
    await frameHasKeyboard(frame);
    expect(frames()).toEqual([]);
    expect(page.editor.view.hasFocus()).toBe(true);
  });

  it("has nobody in a frame that is drawn anew, as when the server says again what it shows", async () => {
    vi.stubGlobal("isSecureContext", true);
    const { links, offers } = fakeLinks();
    openLinks(linkLine("e", "embed", VIDEO), links);
    await userEvent.click(screen.getByRole("button", { name: "Show the video" }));
    const first = offers.get();
    act(() => offers.set({ is: "loading" }));
    expect(frames()).toEqual([]);
    act(() => offers.set(first));
    const [frame] = frames();
    if (frame === undefined) throw new Error("There is no frame");
    expect(shield()).toBeVisible();
    await frameHasKeyboard(frame);
    expect(frames()).toEqual([]);
  });

  it("gives the keyboard back to the text from a player that was drawn anew while the reader typed", async () => {
    vi.stubGlobal("isSecureContext", true);
    const { links, offers } = fakeLinks();
    const page = openLinks(linkLine("e", "embed", VIDEO), links);
    await userEvent.click(screen.getByRole("button", { name: "Show the video" }));
    caretAt(page, [0, 2]);
    // The keyboard stays in the text while the frame is drawn anew, and nothing says so to the new one.
    const said = offers.get();
    act(() => offers.set({ is: "loading" }));
    act(() => offers.set(said));
    expect(page.editor.view.hasFocus()).toBe(true);
    const [frame] = frames();
    if (frame === undefined) throw new Error("There is no frame");
    await frameHasKeyboard(frame);
    expect(frames()).toEqual([]);
    expect(page.editor.view.hasFocus()).toBe(true);
  });

  it("gives the keyboard to the text when a player takes it from a reader who had it nowhere", async () => {
    const { page, frame } = await shown();
    // A press beside everything: nothing of the page has the keyboard.
    fireEvent.pointerDown(document.body);
    act(() => screen.getByRole("group", { name: "Vimeo: vimeo.com/76979871" }).blur());
    expect(document.body).toHaveFocus();
    await frameHasKeyboard(frame);
    expect(frames()).toEqual([]);
    expect(page.editor.view.hasFocus()).toBe(true);
  });
});

describe("what the frame of a player may do", () => {
  it("is to run its scripts and to open tabs where the app was served safely, for every site", () => {
    for (const site of EMBED_KINDS) {
      expect(sandboxOf(site, "secure").split(" ").toSorted()).toEqual([
        "allow-popups",
        "allow-popups-to-escape-sandbox",
        "allow-same-origin",
        "allow-scripts",
      ]);
    }
  });

  it.each(["plain", "app"] as const)(
    "is to open no tab at all where a tab would be held to nothing, or where there is none: %s",
    (served) => {
      for (const site of EMBED_KINDS) {
        expect(sandboxOf(site, served).split(" ").toSorted()).toEqual([
          "allow-same-origin",
          "allow-scripts",
        ]);
      }
    },
  );

  it("is what the frame of the block has where the app was served safely, and the player opens its own tabs", async () => {
    const { frame } = await shown("secure");
    expect(frame).toHaveAttribute("sandbox", sandboxOf("vimeo", "secure"));
    expect(screen.queryByText(/opens no tab/)).not.toBeInTheDocument();
    expect(screen.queryByRole("link", { name: "Open the link" })).not.toBeInTheDocument();
  });

  it.each([
    ["plain", "A player opens no tab on a server without https."],
    ["app", "A player opens no tab in the desktop app."],
  ] as const)(
    "is less otherwise, and the block has a link of ours to the address: %s",
    async (served, why) => {
      expect(NO_TABS[served]).toBe(why);
      const { frame } = await shown(served);
      expect(frame).toHaveAttribute("sandbox", sandboxOf("vimeo", served));
      expect(screen.getByText(why, { exact: false })).toBeVisible();
      const link = screen.getByRole("link", { name: "Open the link" });
      expect(link).toHaveAttribute("href", VIDEO);
      expect(link).toHaveAttribute("target", "_blank");
      expect(link).toHaveAttribute("rel", "noopener noreferrer");
    },
  );
});

describe("the picture in the room of a player before the press", () => {
  it("is the one that this server has of the link, and none where previews are turned off", () => {
    const stored = [preview(VIDEO, "ready", FOUND)];
    const on = openLinks(linkLine("e", "embed", VIDEO), fakeLinks(stored).links);
    expect(blockOf(on).querySelector("img")).toHaveAttribute("src", `/files/${FOUND.picture}`);
    // Where previews are off nobody is shown a stored one, and its picture is a part of it.
    const off = fakeLinks(stored, { link_previews: "off" }).links;
    expect(
      blockOf(openLinks(linkLine("e", "embed", VIDEO), off, 101)).querySelector("img"),
    ).toBeNull();
    expect(screen.getAllByRole("button", { name: "Show the video" })).toHaveLength(2);
  });
});

describe("a press", () => {
  it("is for the block that was pressed: another block with the same video stays a card", async () => {
    const { links, offers } = fakeLinks();
    const page = openLinks(linkLine("e", "embed", VIDEO), links);
    act(() => {
      page.editor.commands.insertContentAt(
        page.editor.state.doc.content.size,
        linkLine("f", "embed", VIDEO),
      );
    });
    const [first] = screen.getAllByRole("button", { name: "Show the video" });
    if (first === undefined) throw new Error("There is no button");
    await userEvent.click(first);
    // Both blocks are drawn anew, as when the server says again what it shows.
    const said = offers.get();
    act(() => offers.set({ is: "loading" }));
    act(() => offers.set(said));
    expect(frames().map((frame) => frame.getAttribute("src"))).toEqual([FRAME]);
    expect(screen.getAllByRole("button", { name: "Show the video" })).toHaveLength(1);
  });

  it("is for the address that was pressed: another video in the same block is a card again", async () => {
    const page = openLinks(linkLine("e", "embed", VIDEO), fakeLinks().links);
    await userEvent.click(screen.getByRole("button", { name: "Show the video" }));
    expect(frames()).toHaveLength(1);
    // Somebody else, or a program, puts another video into the block.
    const other = "https://vimeo.com/1084537";
    const [from, to] = [
      page.editor.state.doc.child(0).nodeSize,
      page.editor.state.doc.child(1).nodeSize,
    ];
    act(() => {
      page.editor.commands.insertContentAt(
        { from: from + 1, to: from + to - 1 },
        { type: "text", text: other, marks: [{ type: "link", attrs: { href: other } }] },
      );
    });
    expect(page.editor.state.doc.child(1).textContent).toBe(other);
    expect(frames()).toEqual([]);
    expect(screen.getByRole("button", { name: "Show the video" })).toBeVisible();
  });

  it("gives each site what its player needs and nothing more", async () => {
    const allowed: [string, string, string | null][] = [
      ["https://www.loom.com/share/0281766fa2d04bb788eaf19e65135184", "video", "fullscreen"],
      ["https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC", "player", "encrypted-media"],
      ["https://youtu.be/aqz-KE-bpKQ", "video", "fullscreen"],
      [VIDEO, "video", "fullscreen; encrypted-media"],
      ["https://www.openstreetmap.org/#map=15/52.3702/4.8952", "map", null],
    ];
    for (const [at, [href, what, allow]] of allowed.entries()) {
      openLinks(linkLine("e", "embed", href), fakeLinks().links, 100 + at);
      await userEvent.click(screen.getByRole("button", { name: `Show the ${what}` }));
      expect(frames().at(-1)?.getAttribute("allow") ?? null).toBe(allow);
    }
  });
});
