import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { Block, BlockContent, PublicBlock, PublicContent } from "@/api/types";
import { testId } from "@/test/ids";

import { Blocks } from "./blocks";
import { noSources, type BlockSources, type ReadBlock } from "./sources";

const TRIP = "https://example.org/trip";
const VIDEO = "https://vimeo.com/76979871";
const picture = testId("FileId", 7);

const of = (content: BlockContent): Block => ({ id: null, indent: 0, content });
const shared = (content: PublicContent): PublicBlock => ({ indent: 0, content });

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
  it("is its address as a link in an older version of a page, and loads nothing", () => {
    const { container } = show(
      [of({ type: "link_preview", href: TRIP }), of({ type: "embed", href: VIDEO })],
      noSources,
    );
    const links = screen.getAllByRole("link");
    expect(links.map((link) => link.getAttribute("href"))).toEqual([TRIP, VIDEO]);
    expect(links.map((link) => link.textContent)).toEqual([TRIP, VIDEO]);
    for (const link of links) {
      expect(link).toHaveAttribute("target", "_blank");
      expect(link).toHaveAttribute("rel", "noopener noreferrer nofollow");
    }
    expect(container.querySelector("iframe, img")).toBeNull();
  });

  it("is a card for a visitor, from what came with the page, with the picture of this server", () => {
    const { container } = show(
      [shared({ type: "link_preview", href: TRIP, shown: found })],
      visitor,
    );
    const card = screen.getByRole("link", { name: /A trip/ });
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

  it("is the link for a visitor when the server has found nothing, and an embed is never a frame", () => {
    const { container } = show(
      [
        shared({ type: "link_preview", href: TRIP, shown: null }),
        shared({ type: "embed", href: VIDEO }),
      ],
      visitor,
    );
    const links = screen.getAllByRole("link");
    expect(links.map((link) => link.getAttribute("href"))).toEqual([TRIP, VIDEO]);
    expect(links[1]).toHaveTextContent(`${VIDEO} (leaves this site for vimeo.com)`);
    expect(container.querySelector("iframe, img")).toBeNull();
  });

  it("is only its words when the reader is not to get the address, card or not", () => {
    const refusing: BlockSources = { ...visitor, leaving: () => "refused" };
    const { container } = show(
      [
        shared({ type: "link_preview", href: TRIP, shown: found }),
        shared({ type: "embed", href: VIDEO }),
      ],
      refusing,
    );
    expect(screen.queryByRole("link")).not.toBeInTheDocument();
    expect(container).toHaveTextContent(TRIP);
    expect(container.querySelector("iframe, img")).toBeNull();
  });

  it("has no picture that did not come with the page", () => {
    const other = { ...found, picture: testId("FileId", 8) };
    const { container } = show(
      [shared({ type: "link_preview", href: TRIP, shown: other })],
      visitor,
    );
    expect(screen.getByRole("link", { name: /A trip/ })).toBeVisible();
    expect(container.querySelector("img")).toBeNull();
  });
});
