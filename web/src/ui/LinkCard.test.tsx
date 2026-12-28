import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { addressShown, hostShown, LinkCard } from "./LinkCard";

describe("a host on a card", () => {
  it.each([
    ["www.example.org", "example.org"],
    ["example.org", "example.org"],
    ["www.www.example.org", "www.example.org"],
    ["wwwx.example.org", "wwwx.example.org"],
    ["docs.www.example.org", "docs.www.example.org"],
    ["www", "www"],
  ])("%s is shown as %s", (host, shown) => {
    expect(hostShown(host)).toBe(shown);
  });
});

describe("an address in few letters", () => {
  it.each([
    ["https://example.org/", "example.org"],
    ["http://example.org/a/", "example.org/a"],
    ["HTTPS://example.org/a?b=1", "example.org/a?b=1"],
  ])("%s is shown as %s", (href, shown) => {
    expect(addressShown(href)).toBe(shown);
  });
});

describe("a card for a link", () => {
  const card = () => screen.getByRole("link");

  it("is the link, in a tab that knows nothing of this one, with words as text", () => {
    render(
      <LinkCard
        href="https://example.org/trip"
        title="<b>A trip</b>"
        description="By the sea"
        host="www.example.org"
        picture="/files/7"
      />,
    );
    expect(card()).toHaveAttribute("href", "https://example.org/trip");
    expect(card()).toHaveAttribute("target", "_blank");
    expect(card()).toHaveAttribute("rel", "noopener noreferrer");
    expect(screen.getByText("<b>A trip</b>")).toBeVisible();
    expect(card().querySelector("b")).toBeNull();
    expect(screen.getByText("example.org")).toBeVisible();
    // The whole name is there for whoever points at it.
    expect(screen.getByTitle("www.example.org")).toBeVisible();
    expect(card().querySelector("img")).toHaveAttribute("src", "/files/7");
  });

  it("says the address when nothing else is known, and has no picture then", () => {
    render(
      <LinkCard
        href="https://example.org/trip/"
        title={null}
        description={null}
        host={null}
        picture={null}
        rel="noopener noreferrer nofollow"
      />,
    );
    expect(card()).toHaveTextContent("example.org/trip");
    expect(card()).toHaveAttribute("rel", "noopener noreferrer nofollow");
    expect(card().querySelector("img")).toBeNull();
  });

  it("goes on without a picture that does not load", () => {
    render(
      <LinkCard
        href="https://example.org/"
        title="A"
        description={null}
        host={null}
        picture="/x"
      />,
    );
    const picture = card().querySelector("img");
    if (picture) fireEvent.error(picture);
    expect(card().querySelector("img")).toBeNull();
    expect(card()).toHaveTextContent("A");
  });
});
