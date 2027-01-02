import { expect, it } from "vitest";

import { EMBED_KINDS, type EmbedKind } from "@/lib/embeds/sites";

import { embedOf } from "./embed-of";

/**
 * Whatever a writer puts into a link, the address of the frame is the one beginning of its site and
 * then only what was read out of the link: letters and digits of an id of the right length, and
 * numbers of ours. The examples that the server shares hold single links. This holds every link
 * that can be put together of the pieces below, of which there are many more than anybody would
 * write down.
 */
const NUMBER = String.raw`-?\d+(?:\.\d+)?`;
const FRAMES: Record<EmbedKind, RegExp> = {
  youtube:
    /^https:\/\/www\.youtube-nocookie\.com\/embed\/[A-Za-z\d_-]{11}(?:\?start=[1-9]\d{0,4})?$/,
  vimeo: /^https:\/\/player\.vimeo\.com\/video\/\d{1,12}\?dnt=1(?:&h=[A-Za-z\d]{1,40})?$/,
  openstreetmap: new RegExp(
    String.raw`^https://www\.openstreetmap\.org/export/embed\.html\?bbox=${NUMBER}(?:%2C${NUMBER}){3}&layer=mapnik(?:&marker=${NUMBER}%2C${NUMBER})?$`,
  ),
  loom: /^https:\/\/www\.loom\.com\/embed\/[A-Za-z\d]{32}$/,
  spotify:
    /^https:\/\/open\.spotify\.com\/embed\/(?:track|album|playlist|episode|show|artist)\/[A-Za-z\d]{22}$/,
};

/** Numbers that are the same every time, so that a link that fails once fails again. */
function numbers(seed: number): () => number {
  let state = seed;
  return () => {
    state = (state * 1_664_525 + 1_013_904_223) % 4_294_967_296;
    return state / 4_294_967_296;
  };
}

const HOSTS = [
  "www.youtube.com",
  "youtube.com",
  "m.youtube.com",
  "music.youtube.com",
  "youtu.be",
  "www.youtube-nocookie.com",
  "vimeo.com",
  "player.vimeo.com",
  "www.openstreetmap.org",
  "openstreetmap.org",
  "www.loom.com",
  "loom.com",
  "open.spotify.com",
  "youtu.be.example.org",
  "evil.example/youtu.be",
  "youtube.com.example.org",
  "xn--yutube-wqa.com",
  "YOUTUBE.COM",
  "www.www.youtube.com",
  "youtube.com.",
  "open.spotify.com@example.org",
  "example.org#@youtu.be",
  "example.org\\@youtu.be",
  "user:pass@youtu.be",
  "youtu.be:8443",
];
const PATHS = [
  "/watch",
  "/embed/",
  "/shorts/",
  "/live/",
  "/",
  "/video/",
  "/share/",
  "/track/",
  "/album/",
  "/intl-de/track/",
  "/intl-/../embed/",
  "/embed/../watch/",
  "/%2e%2e/",
  "//",
  "/export/embed.html",
  "/playlist/",
  "/artist/",
  "/episode/",
  "/show/",
];
const IDS = [
  "aqz-KE-bpKQ",
  "aqz-KE-bpKQ?autoplay=1",
  "aqz-KE-bpK%26",
  "aqz-KE-bpKQ&list=PL1",
  "aqz-KE-bpK\u0660",
  "../../watch",
  "aqz-KE-bpKQ/extra",
  "76979871",
  "76979871?h=abc",
  "76979871/abcdef0123",
  "769798710000000",
  "-1",
  "1e3",
  "0x10",
  "４２",
  "4a0d1c2b3e4f5a6b7c8d9e0f1a2b3c4d",
  "4a0d1c2b3e4f5a6b7c8d9e0f1a2b3c4%64",
  "11dFghVXANMlKmJXsNCbNl",
  "11dFghVXANMlKmJXsNCbN%6c",
  "11dFghVXANMlKmJXsNCbNl?utm=1&theme=0",
  "a".repeat(11),
  "_".repeat(11),
  "-".repeat(11),
  "",
  "javascript:alert(1)",
  "%0d%0aSet-Cookie:x",
  "<script>",
  '"onload="x',
  "aqz-KE-bpKQ#t=1",
];
const QUERIES = [
  "",
  "?v=aqz-KE-bpKQ",
  "?v=aqz-KE-bpKQ&v=evil",
  "?v=aqz-KE-bpKQ&t=90",
  "?t=1h2m3s",
  "?t=1e9",
  "?start=-5",
  "?start=99999999999999999999",
  "?t=90%26autoplay%3D1",
  "?t=١٢",
  "?h=abcdef",
  "?h=abc%26autoplay%3D1",
  "?h=" + "a".repeat(41),
  "?mlat=52.5&mlon=13.4",
  "?mlat=1e2&mlon=13",
  "?mlat=52.5%26x%3D1&mlon=13",
  "?v=aqz-KE-bpKQ&list=PLx&index=2",
  "?v[]=aqz-KE-bpKQ",
  "?V=aqz-KE-bpKQ",
  "?v=aqz-KE-bpKQ%00",
  "?si=track&utm_source=copy",
];
const HASHES = [
  "",
  "#map=15/52.3702/4.8952",
  "#map=15/52.3702/4.8952&layers=N",
  "#map=1e1/52/4",
  "#map=15/95/4",
  "#map=15/52/4/extra",
  "#map=-1/52/4",
  "#map=15/52.3702/4.8952%26marker%3D0",
  "#map=19./-.5/+4",
  "#map=0/0/0",
  "#map=15/NaN/Infinity",
  "#layers=N&map=3/85/180",
  "#map=15/52,3702/4,8952",
  "#map=0x10/52/4",
  "#map=15/52/4&map=1/2/3",
  "#t=30",
];

const SCHEMES = ["http://", "HTTPS://", "https:/", "//"];

it("the frame of any link is the beginning of its site and what was read out of the link", () => {
  const next = numbers(20_261_228);
  const pick = (items: readonly string[]): string => items[Math.floor(next() * items.length)] ?? "";
  const seen = new Set<EmbedKind>();
  const wrong: string[] = [];
  for (let nth = 0; nth < 60_000; nth++) {
    const scheme = next() < 0.9 ? "https://" : pick(SCHEMES);
    const href = `${scheme}${pick(HOSTS)}${pick(PATHS)}${pick(IDS)}${pick(QUERIES)}${pick(HASHES)}`;
    const embed = embedOf(href);
    if (embed === null) continue;
    seen.add(embed.kind);
    if (!FRAMES[embed.kind].test(embed.frame)) wrong.push(`${href} -> ${embed.frame}`);
  }
  // Every kind was reached, so the pieces make links that count.
  expect([...seen].toSorted()).toEqual([...EMBED_KINDS].toSorted());
  expect(wrong.slice(0, 20)).toEqual([]);
});
