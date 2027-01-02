import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import type { PublicBlock } from "@/api/types";
import { mockApi } from "@/test/api-mock";
import { watchAdded } from "@/test/diagrams";
import { comes, frames, lastFrame, ready, says } from "@/test/frames";
import {
  FRAME_TITLE,
  HAS_SCRIPTS,
  HTML_HEIGHT,
  LOST,
  MOST_BY_ITSELF,
  UNKNOWN,
  WAY_IN,
  WAY_OUT,
} from "@/ui/shown/html";

import { open, S, secret, shared } from "./testing";

/** What a stranger could write to get at the reader: something that runs, leads away, or asks. */
const SOURCE =
  '<b id="made">bold</b><script>run()</script><a href="https://example.org">out</a>' +
  '<form action="https://example.org"><input name="password"></form>';

const html = (text: string, height: number | null = null): PublicBlock => ({
  indent: 0,
  content: { type: "html", height, text },
});

/** Somebody without an account opens a page with these blocks. The server is asked for the page alone. */
function visit(...blocks: PublicBlock[]) {
  const api = mockApi({ [`GET ${S}`]: () => shared({ shows: "page", blocks }) });
  return { api, ...open(`/shared/${secret}`) };
}

const framed = (count = 1) => waitFor(() => expect(frames()).toHaveLength(count));

/** How high the place of each frame is. */
const rooms = () => frames().map((frame) => frame.parentElement?.style.blockSize);

describe("an HTML block on the page of a public link", () => {
  it("is shown in the frame of the empty page, which is handed its source, and is never a part of this page", async () => {
    const sources = watchAdded("pre");
    const smuggled = watchAdded('#made, script, form, input, a[href*="example.org"]');
    const { api, container } = visit(html(SOURCE, 300));
    // A place for it while it is on its way, as high as its writer made the block.
    const waiting = await screen.findByRole("status", { name: "Loading the HTML block" });
    expect(waiting.firstElementChild).toHaveStyle({ blockSize: "300px" });
    await framed();
    expect(waiting).not.toBeInTheDocument();
    expect(rooms()).toEqual(["300px"]);

    // The frame is the one of the editor: the empty page of this server, locked, and not to be used yet.
    const frame = lastFrame();
    expect(frame).toHaveAttribute("src", "/sandbox/still");
    expect(frame).toHaveAttribute("sandbox", "allow-scripts");
    expect(frame).toHaveAttribute("title", FRAME_TITLE);
    expect(frame.referrerPolicy).toBe("no-referrer");
    expect(frame.inert).toBe(true);
    // The source goes into the frame, once, and nowhere else.
    expect(ready(frame)).toEqual([[{ html: SOURCE }, "*"]]);
    expect(ready(frame)).toHaveLength(1);
    says(frame, { is: "drawn", hasScript: true });
    expect(screen.getByText(HAS_SCRIPTS)).toBeVisible();
    expect(sources()).toEqual([]);
    expect(smuggled()).toEqual([]);
    expect(container).not.toHaveTextContent("bold");

    // A head of this site says what the block is. There is nothing to edit, and nothing more is asked.
    expect(screen.getByText("HTML")).toBeVisible();
    expect(screen.queryByRole("button", { name: /actions|source|code/i })).not.toBeInTheDocument();
    expect(screen.queryByRole("slider")).not.toBeInTheDocument();
    expect(api.calls(`GET ${S}`)).toHaveLength(1);
  });

  it("is as high as its writer made it, and else as what it shows, within limits", async () => {
    visit(html("<p>a</p>", 300), html("<p>b</p>"));
    await framed(2);
    expect(rooms()).toEqual(["300px", `${UNKNOWN}px`]);
    for (const frame of frames()) comes(frame, 250);
    await waitFor(() => expect(rooms()).toEqual(["300px", "250px"]));
    says(lastFrame(), { is: "height", height: 1e9 });
    await waitFor(() => expect(rooms()).toEqual(["300px", `${MOST_BY_ITSELF}px`]));
  });

  // The server stores no such height. Whatever comes, the page holds it to what may be stored.
  it("is never higher or lower than a block may be stored, whatever height comes with it", async () => {
    visit(html("<p>a</p>", 1e9), html("<p>b</p>", 1));
    await framed(2);
    expect(rooms()).toEqual([`${HTML_HEIGHT.max}px`, `${HTML_HEIGHT.min}px`]);
    for (const frame of frames()) comes(frame, 250);
    expect(rooms()).toEqual([`${HTML_HEIGHT.max}px`, `${HTML_HEIGHT.min}px`]);
  });

  it("takes the keyboard only after a press on a button of this page, and Escape gives it back to that", async () => {
    visit(html("<input>"));
    await framed();
    const frame = lastFrame();
    comes(frame);
    // What the frame says changes nothing about that: only a press of the reader does.
    says(frame, { is: "enter" });
    says(frame, { is: "focus" });
    expect(frame.inert).toBe(true);
    await userEvent.click(screen.getByRole("button", { name: WAY_IN }));
    expect(frame.inert).toBe(false);
    expect(screen.getByText(WAY_OUT)).toBeVisible();
    expect(screen.queryByRole("button", { name: WAY_IN })).not.toBeInTheDocument();
    says(frame, { is: "leave" });
    expect(frame.inert).toBe(true);
    expect(screen.queryByText(WAY_OUT)).not.toBeInTheDocument();
    await waitFor(() => expect(screen.getByRole("button", { name: WAY_IN })).toHaveFocus());
  });

  it("makes the player of another site a card again when the reader goes into it", async () => {
    vi.stubGlobal("isSecureContext", true);
    const film: PublicBlock = {
      indent: 0,
      content: { type: "embed", href: "https://vimeo.com/76979871", picture: null },
    };
    visit(film, html("<input>"));
    await userEvent.click(await screen.findByRole("button", { name: "Show the video" }));
    const player = () => document.querySelector('iframe[src^="https://player.vimeo.com/"]');
    expect(player()).not.toBeNull();
    await waitFor(() => expect(screen.queryByTitle(FRAME_TITLE)).not.toBeNull());
    comes(lastFrame());
    await userEvent.click(screen.getByRole("button", { name: WAY_IN }));
    expect(player()).toBeNull();
    vi.unstubAllGlobals();
  });

  it("says so when the empty page does not come, and tries again", async () => {
    visit(html("<p>a</p>"));
    await framed();
    vi.useFakeTimers();
    lastFrame().dispatchEvent(new Event("load"));
    act(() => void vi.runAllTimers());
    vi.useRealTimers();
    expect(screen.getByText(LOST)).toBeVisible();
    const [lost] = frames();
    await userEvent.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(frames()).not.toContain(lost));
    comes(lastFrame());
    expect(screen.queryByText(LOST)).not.toBeInTheDocument();
  });

  it("is code like any other while nothing is written in it", async () => {
    const { container } = visit(html("  \n"));
    await waitFor(() => expect(container.querySelectorAll("pre code")).toHaveLength(1));
    expect(frames()).toEqual([]);
    expect(screen.queryByRole("status", { name: /^Loading/ })).not.toBeInTheDocument();
  });
});
