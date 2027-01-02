import { describe, expect, it } from "vitest";

import { places } from "@/lib/embeds/places";
import { EMBED_KINDS, SITES } from "@/lib/embeds/sites";

import { embedOf } from "./embed-of";

/** What the server says: its kinds, and what its own rules make of every example. */
const generated = import.meta.glob<{ sites: unknown[]; cases: { href: string; embed: unknown }[] }>(
  "../editor/contract/generated/embeds.json",
  { eager: true, import: "default" },
);
const [server] = Object.values(generated);
if (server === undefined) throw new Error("embeds.json is missing");

describe("what a page shows of other sites", () => {
  it("is of the sites that the server allows frames of, and of no other", () => {
    expect(EMBED_KINDS.map((kind) => ({ kind, ...SITES[kind] }))).toEqual(server.sites);
  });

  it("is in the frame that the server's rules make for each example, or is a link", () => {
    expect(server.cases.length).toBeGreaterThan(50);
    const ours = server.cases.map(({ href }) => ({ href, embed: embedOf(href) }));
    expect(ours).toEqual(server.cases);
    expect(ours.filter(({ embed }) => embed === null).length).toBeGreaterThan(20);
  });

  it("has no frame anywhere but below the address of its site", () => {
    for (const { href } of server.cases) {
      const embed = embedOf(href);
      if (embed !== null) expect(embed.frame.startsWith(SITES[embed.kind].source)).toBe(true);
    }
  });

  it("takes nothing of a link as it is: what somebody adds to one is not in the frame", () => {
    const frames = [
      "https://www.youtube.com/watch?v=aqz-KE-bpKQ&autoplay=1&origin=https://evil.example",
      "https://youtu.be/aqz-KE-bpKQ?t=5&enablejsapi=1#x",
      "https://vimeo.com/76979871?autoplay=1",
      "https://www.loom.com/share/0281766fa2d04bb788eaf19e65135184?autoplay=1#x",
      "https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC?utm_source=x",
    ].map((href) => embedOf(href)?.frame);
    expect(frames).toEqual([
      "https://www.youtube-nocookie.com/embed/aqz-KE-bpKQ",
      "https://www.youtube-nocookie.com/embed/aqz-KE-bpKQ?start=5",
      "https://player.vimeo.com/video/76979871?dnt=1",
      "https://www.loom.com/embed/0281766fa2d04bb788eaf19e65135184",
      "https://open.spotify.com/embed/track/4uLU6hMCjMI75M1A2tKUQC",
    ]);
  });

  it("is nothing for what is no address of the web", () => {
    for (const href of ["", "youtu.be/aqz-KE-bpKQ", "ftp://youtu.be/aqz-KE-bpKQ", "https://"]) {
      expect(embedOf(href)).toBeNull();
    }
  });
});

describe("a number with five places", () => {
  it.each([
    [0, "0.00000"],
    [-0, "-0.00000"],
    [-0.000001, "-0.00000"],
    [4.8952, "4.89520"],
    [-179.99999, "-179.99999"],
    [180, "180.00000"],
    // Between two: the even one, which `toFixed` does not take.
    [0.015625, "0.01562"],
    [0.046875, "0.04688"],
    [-0.015625, "-0.01562"],
    [52.3702, "52.37020"],
  ])("%s is written %s, as the server writes it", (value, written) => {
    expect(places(value)).toBe(written);
  });
});
