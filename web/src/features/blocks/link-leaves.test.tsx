import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { Block, BlockContent, Inline, PublicBlock, PublicContent } from "@/api/types";
import { testId } from "@/test/ids";

import { Blocks } from "./blocks";
import { noSources, type BlockSources, type ReadBlock } from "./sources";

const TRIP = "https://example.org/trip";
const VIDEO = "https://vimeo.com/76979871";
const picture = testId("FileId", 7);

const of = (content: BlockContent): Block => ({ id: null, indent: 0, content });
const shared = (content: PublicContent): PublicBlock => ({ indent: 0, content });
/** The line of a block that shows a link: its words, which lead to the address. */
const line = (words: string, href: string): Inline[] => [
  { type: "text", text: words, marks: [{ type: "link", href }] },
];

/** A visitor: told where a link leaves for, and given the files that came with the page. */
const visitor: BlockSources = {
  ...noSources,
  file: (id, disposition) => (id === picture ? `/shared/files/${id}?${disposition}` : null),
  leaving: () => "marked",
};

const found = { title: "A trip", description: "By the sea", host: "www.example.org", picture };

const show = (blocks: ReadBlock[], sources: BlockSources) =>
  render(<Blocks blocks={blocks} sources={sources} />);

describe("a link that a page shows as a preview or as an embed, to read", () => {
  it("is its line with its words in an older version of a page, and loads nothing", () => {
    const { container } = show(
      [
        of({ type: "link_preview", text: line("Our plan for June", TRIP) }),
        of({ type: "embed", text: line(VIDEO, VIDEO) }),
      ],
      noSources,
    );
    const links = screen.getAllByRole("link");
    expect(links.map((link) => link.getAttribute("href"))).toEqual([TRIP, VIDEO]);
    expect(links.map((link) => link.textContent)).toEqual(["Our plan for June", VIDEO]);
    for (const link of links) {
      expect(link).toHaveAttribute("target", "_blank");
      expect(link).toHaveAttribute("rel", "noopener noreferrer nofollow");
    }
    expect(container.querySelector("iframe, img, [data-link-card]")).toBeNull();
  });

  it("is a card for a visitor, from what came with the page, with the picture of this server", async () => {
    const { container } = show(
      [shared({ type: "link_preview", href: TRIP, shown: found })],
      visitor,
    );
    // The link is there before the code of its card is, and works as well.
    expect(screen.getByRole("link")).toHaveAttribute("href", TRIP);
    const card = await screen.findByRole("link", { name: /A trip/ });
    expect(card).toHaveAttribute("href", TRIP);
    expect(card).toHaveAttribute("target", "_blank");
    expect(card).toHaveAttribute("rel", "noopener noreferrer nofollow");
    expect(card).toHaveTextContent("By the sea");
    expect(card).toHaveTextContent("example.org");
    expect(container.querySelector("img")).toHaveAttribute(
      "src",
      `/shared/files/${picture}?inline`,
    );
  });

  it("names the host that the link leads to, whatever host answered when it was fetched", async () => {
    const sent = { ...found, title: "A bank", host: "www.bank.example" };
    show(
      [shared({ type: "link_preview", href: "https://sender.example/x", shown: sent })],
      visitor,
    );
    const card = await screen.findByRole("link", { name: /A bank/ });
    expect(card).toHaveAttribute("href", "https://sender.example/x");
    expect(card).toHaveTextContent("sender.example (sent on to bank.example)");
  });

  it("is only its words when the reader is not to get the address, card or not", () => {
    const refusing: BlockSources = { ...visitor, leaving: () => "refused" };
    const { container } = show(
      [shared({ type: "link_preview", href: TRIP, shown: found })],
      refusing,
    );
    expect(screen.queryByRole("link")).not.toBeInTheDocument();
    expect(container).toHaveTextContent(TRIP);
    expect(container.querySelector("iframe, img, [data-link-card]")).toBeNull();
  });

  it("is no card for an address that does not leave this server, whatever came with it", () => {
    const plan = testId("PageId", 3);
    const inside: BlockSources = {
      ...visitor,
      page: (id) => (id === plan ? { title: "Plan", icon: null, href: "/shared/plan" } : null),
    };
    const { container } = show(
      [shared({ type: "link_preview", href: `zettel:page/${plan}`, shown: found })],
      inside,
    );
    expect(screen.getByRole("link")).toHaveAttribute("href", "/shared/plan");
    expect(container.querySelector("img, [data-link-card]")).toBeNull();
  });

  it("has no picture that did not come with the page", async () => {
    const other = { ...found, picture: testId("FileId", 8) };
    const { container } = show(
      [shared({ type: "link_preview", href: TRIP, shown: other })],
      visitor,
    );
    expect(await screen.findByRole("link", { name: /A trip/ })).toBeVisible();
    expect(container.querySelector("img")).toBeNull();
  });
});
