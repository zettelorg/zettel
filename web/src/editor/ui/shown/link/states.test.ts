import { describe, expect, it } from "vitest";

import type { LinkPreview, LinkPreviewContent, LinkPreviewState } from "@/api/types";
import { testId, testTime } from "@/test/ids";

import type { Asked, Offers, Try } from "./links";
import { embedState, type LinkNews, previewState } from "./states";

const TRIP = "https://example.org/trip";
const VIDEO = "https://vimeo.com/76979871";

const here = <Value>(value: Value): Asked<Value> => ({ is: "here", value });
const offers = (link_previews: "on" | "off", embeds: "on" | "off"): Asked<Offers> =>
  here({ link_previews, embeds });

const found: LinkPreviewContent = {
  title: "A trip",
  description: null,
  host: "www.example.org",
  picture: null,
  fetched_at: testTime("2026-03-01T10:00:00Z"),
};

const preview = (state: LinkPreviewState, shown: LinkPreviewContent | null): LinkPreview => ({
  id: testId("LinkPreviewId", 1),
  href: TRIP,
  state,
  shown,
});

function news(
  stored: LinkPreview | null,
  tries: [string, Try][] = [],
  shows: Asked<Offers> = offers("on", "on"),
): LinkNews {
  const previews = here(new Map(stored === null ? [] : [[stored.href, stored]]));
  return { offers: shows, previews, tries: new Map(tries) };
}

describe("what a preview shows", () => {
  it.each([
    ["nothing was asked of the server", news(null), { is: "none" }],
    ["the server is fetching", news(preview("waiting", null)), { is: "waiting", found: null }],
    ["it fetches again", news(preview("waiting", found)), { is: "waiting", found }],
    ["something was found", news(preview("ready", found)), { is: "ready", found }],
    ["nothing could be fetched", news(preview("failed", null)), { is: "failed", found: null }],
    ["a later try failed", news(preview("failed", found)), { is: "failed", found }],
    [
      "ready with nothing is a failure",
      news(preview("ready", null)),
      { is: "failed", found: null },
    ],
    ["somebody here asks", news(null, [[TRIP, { is: "asking" }]]), { is: "asking", found: null }],
    [
      "somebody asks again",
      news(preview("ready", found), [[TRIP, { is: "asking" }]]),
      { is: "asking", found },
    ],
    [
      "the server refused, and nothing was stored",
      news(null, [[TRIP, { is: "refused", words: "Too many.", over: null }]]),
      { is: "refused", words: "Too many.", found: null },
    ],
    ["a try for another link", news(null, [[VIDEO, { is: "asking" }]]), { is: "none" }],
    ["previews are off", news(preview("ready", found), [], offers("off", "on")), { is: "off" }],
  ] as const)("when %s", (_when, known, state) => {
    expect(previewState(known, TRIP)).toEqual(state);
  });

  it("keeps a refusal for as long as what the server has of the link is what it was then", () => {
    const stored = preview("ready", found);
    const refused: Try = { is: "refused", words: "Too many.", over: stored };
    expect(previewState(news(stored, [[TRIP, refused]]), TRIP)).toEqual({
      is: "refused",
      words: "Too many.",
      found,
    });
    // Somebody else asked meanwhile, and the server has another answer: the refusal says nothing more.
    const newer = preview("ready", { ...found, title: "A trip, told anew" });
    expect(previewState(news(newer, [[TRIP, refused]]), TRIP)).toEqual({
      is: "ready",
      found: newer.shown,
    });
    const nothing: Try = { is: "refused", words: "Too many.", over: null };
    expect(previewState(news(stored, [[TRIP, nothing]]), TRIP)).toEqual({ is: "ready", found });
  });

  it("waits for both answers of the server, and says when one did not come", () => {
    const loading: Asked<never> = { is: "loading" };
    const failed: Asked<never> = { is: "failed" };
    const known = news(preview("ready", found));
    expect(previewState({ ...known, offers: loading }, TRIP)).toEqual({ is: "loading" });
    expect(previewState({ ...known, previews: loading }, TRIP)).toEqual({ is: "loading" });
    expect(previewState({ ...known, offers: failed }, TRIP)).toEqual({ is: "unreachable" });
    expect(previewState({ ...known, previews: failed }, TRIP)).toEqual({ is: "unreachable" });
    // Off is off, whatever else is known.
    expect(previewState({ ...known, offers: offers("off", "on"), previews: failed }, TRIP)).toEqual(
      {
        is: "off",
      },
    );
  });
});

describe("what an embed shows", () => {
  const frame = "https://player.vimeo.com/video/76979871?dnt=1";
  const embed = { kind: "vimeo", frame };

  it("is offered for a link of a site that is known, where the server shows embeds", () => {
    expect(embedState({ offers: offers("on", "on") }, VIDEO)).toEqual({ is: "offered", embed });
    expect(embedState({ offers: offers("off", "on") }, VIDEO)).toEqual({ is: "offered", embed });
  });

  it("is the link where embeds are off, and for a link that no site of ours has", () => {
    expect(embedState({ offers: offers("on", "off") }, VIDEO)).toEqual({ is: "off" });
    expect(embedState({ offers: offers("on", "on") }, TRIP)).toEqual({ is: "unknown" });
    expect(embedState({ offers: { is: "loading" } }, TRIP)).toEqual({ is: "unknown" });
  });

  it("is not offered before the server has said that it shows embeds", () => {
    expect(embedState({ offers: { is: "loading" } }, VIDEO)).toEqual({ is: "loading", embed });
    expect(embedState({ offers: { is: "failed" } }, VIDEO)).toEqual({ is: "unreachable", embed });
  });
});
