import { describe, expect, it } from "vitest";

import { fakeLinks, FOUND, preview, TRIP, VIDEO } from "./testing";
import { otherShows, wantPreview } from "./turn";

describe("asking the server about a link that somebody wants shown", () => {
  it("happens for a link that it knows nothing of, where it shows previews", () => {
    const { links, asked } = fakeLinks([preview(VIDEO, "ready", FOUND)]);
    wantPreview(links, TRIP);
    expect(asked.fetched).toEqual([TRIP]);
  });

  it("does not happen for a link that it was asked about before, whatever became of that", () => {
    for (const state of ["ready", "waiting", "failed"] as const) {
      const { links, asked } = fakeLinks([preview(TRIP, state, null)]);
      wantPreview(links, TRIP);
      expect(asked.fetched).toEqual([]);
    }
  });

  it("does not happen where the server shows no previews, or has not said so", () => {
    const off = fakeLinks([], { link_previews: "off" });
    wantPreview(off.links, TRIP);
    expect(off.asked.fetched).toEqual([]);
    for (const unknown of [{ is: "loading" }, { is: "failed" }] as const) {
      const { links, offers, asked } = fakeLinks();
      offers.set(unknown);
      wantPreview(links, TRIP);
      expect(asked.fetched).toEqual([]);
    }
  });
});

describe("what a link can be shown as beside what it is", () => {
  const all = { link_previews: "on", embeds: "on" } as const;

  it("is a preview for every link, and an embed for a link of a site that has a frame", () => {
    expect(otherShows(all, VIDEO, null)).toEqual(["link_preview", "embed"]);
    expect(otherShows(all, TRIP, null)).toEqual(["link_preview"]);
    expect(otherShows(all, VIDEO, "embed")).toEqual(["link_preview"]);
    expect(otherShows(all, TRIP, "link_preview")).toEqual([]);
  });

  it("is nothing that the server does not show", () => {
    expect(otherShows({ ...all, embeds: "off" }, VIDEO, null)).toEqual(["link_preview"]);
    expect(otherShows({ ...all, link_previews: "off" }, VIDEO, null)).toEqual(["embed"]);
  });
});
