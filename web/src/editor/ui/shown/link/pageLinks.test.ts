import { waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { ApiError } from "@/api/errors";

import type { LinkSource } from "./links";
import { pageLinks } from "./pageLinks";
import { fakeLinks, TRIP } from "./testing";

/** A server that takes what it is asked when the test says so. */
function source() {
  const asked: { href: string; took: () => void; refused: (error: unknown) => void }[] = [];
  const { offers, previews, again, picture } = fakeLinks().links;
  const given: LinkSource = {
    offers,
    previews,
    again,
    picture,
    find: (href) =>
      new Promise<void>((took, refused) => {
        asked.push({ href, took, refused });
      }),
  };
  return { asked, links: pageLinks(given), given };
}

describe("what whoever has a page open asks about its links", () => {
  it("is asked of the server once for a press, and is no try any more when the server took it", async () => {
    const { asked, links, given } = source();
    expect(links.previews).toBe(given.previews);
    links.ask(TRIP);
    links.ask(TRIP);
    expect(links.tries.get().get(TRIP)).toEqual({ is: "asking" });
    expect(asked.map(({ href }) => href)).toEqual([TRIP]);
    asked[0]?.took();
    await waitFor(() => expect(links.tries.get().size).toBe(0));
  });

  it("says in the server's words why it was not taken, and can be asked again", async () => {
    const words = "Too many previews were asked for. Try again in a minute.";
    const { asked, links } = source();
    links.ask(TRIP);
    const body = { code: "rate_limited", message: words, field: null, made: null } as const;
    asked[0]?.refused(new ApiError(429, "POST failed", body));
    // It is a refusal about what the server had of the link then: nothing.
    await waitFor(() =>
      expect(links.tries.get().get(TRIP)).toEqual({ is: "refused", words, over: null }),
    );
    links.ask(TRIP);
    expect(asked).toHaveLength(2);
  });
});
