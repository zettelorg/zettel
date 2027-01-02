import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { testId } from "@/test/ids";

import { Blocks } from "./blocks";
import { type BlockSources, noSources, type ReadBlock } from "./sources";

const FILM = "https://vimeo.com/76979871";
const OTHER = "https://vimeo.com/1084537";

const embed = (
  href: string,
  picture: ReturnType<typeof testId<"FileId">> | null = null,
): ReadBlock => ({
  indent: 0,
  content: { type: "embed", href, picture },
});

const visitor = (): BlockSources => ({
  ...noSources,
  file: (id) => `/file/${id}`,
  leaving: () => "marked",
  playing: {},
});

const frames = () => [...document.querySelectorAll("iframe")];

beforeEach(() => vi.stubGlobal("isSecureContext", true));

describe("a player of another site, for a visitor", () => {
  it("is a card of ours until it is asked for, and then the one frame of the page", async () => {
    const user = userEvent.setup();
    const picture = testId("FileId", 5);
    render(<Blocks blocks={[embed(FILM, picture), embed(OTHER)]} sources={visitor()} />);
    const [first, second] = await screen.findAllByRole("button", { name: "Show the video" });
    if (first === undefined || second === undefined) throw new Error("There are two");
    expect(frames()).toEqual([]);
    expect(document.querySelector("img")).toHaveAttribute("src", `/file/${picture}`);
    expect(screen.getAllByText(/Vimeo then gets your internet address/)).toHaveLength(2);

    await user.click(first);
    expect(frames().map((frame) => frame.getAttribute("src"))).toEqual([
      "https://player.vimeo.com/video/76979871?dnt=1",
    ]);
    expect(frames()[0]).toHaveAttribute("referrerpolicy", "no-referrer");
    expect(screen.getByRole("group", { name: "Vimeo: vimeo.com/76979871" })).toHaveFocus();
    await user.click(screen.getByRole("button", { name: "Show the video" }));
    expect(frames().map((frame) => frame.getAttribute("src"))).toEqual([
      "https://player.vimeo.com/video/1084537?dnt=1",
    ]);
    await user.click(screen.getByRole("button", { name: "Stop showing the video" }));
    expect(frames()).toEqual([]);
  });

  it("has a link that says where it leads", async () => {
    render(<Blocks blocks={[embed(FILM)]} sources={visitor()} />);
    await screen.findByRole("button", { name: "Show the video" });
    const link = screen.getByRole("link", { name: /^Open link/ });
    expect(link).toHaveAttribute("href", FILM);
    expect(within(link).getByText(/leaves this site for vimeo\.com/)).toBeInTheDocument();
  });

  it("is its link for a site that nobody here knows, and where no player is given", async () => {
    const unknown = "https://example.org/film";
    const { rerender } = render(<Blocks blocks={[embed(unknown)]} sources={visitor()} />);
    expect(await screen.findByRole("link", { name: /example\.org/ })).toBeInTheDocument();
    rerender(<Blocks blocks={[embed(FILM)]} sources={{ ...noSources }} />);
    expect(await screen.findByRole("link", { name: /vimeo\.com/ })).toBeInTheDocument();
    expect(screen.queryByRole("button")).toBeNull();
  });
});
