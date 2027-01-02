import { places } from "@/lib/embeds/places";
import { EMBED_KINDS, type EmbedKind, SITES } from "@/lib/embeds/sites";

import { parseWebLink } from "./href";

/** What to put into the frame for a link. */
export interface Embed {
  kind: EmbedKind;
  frame: string;
}

/** The host without the `www.` that most sites take or leave. */
const hostOf = (link: URL): string => link.hostname.replace(/^www\./, "");

/** The parts of the path, without empty ones. */
const partsOf = (link: URL): string[] => link.pathname.split("/").filter((part) => part !== "");

const ID = /^[A-Za-z\d]+$/;
const YOUTUBE_ID = /^[A-Za-z\d_-]{11}$/;

/** Letters and digits, so many of them. */
const isId = (text: string, least: number, most: number): boolean =>
  ID.test(text) && text.length >= least && text.length <= most;

const UNITS: Record<string, number> = { h: 3600, m: 60, s: 1 };

/** `90`, `90s` or `1h2m3s`, up to a day. */
function seconds(text: string): number | null {
  let [all, number] = [0, ""];
  for (const letter of text) {
    if (letter >= "0" && letter <= "9") {
      number += letter;
      continue;
    }
    const unit = UNITS[letter];
    if (unit === undefined || number === "") return null;
    all += Number(number) * unit;
    number = "";
  }
  if (number !== "") all += Number(number);
  return all >= 1 && all <= 86_400 ? all : null;
}

const WATCHED = ["youtube.com", "m.youtube.com", "music.youtube.com"];
const PLAYED = ["youtube.com", "m.youtube.com", "youtube-nocookie.com"];
const PLAYS = ["shorts", "live", "embed"];

function youtubeId(link: URL): string | null {
  const [host, parts] = [hostOf(link), partsOf(link)];
  const [first, second] = parts;
  if (host === "youtu.be" && parts.length === 1) return first ?? null;
  if (WATCHED.includes(host) && parts.length === 1 && first === "watch") {
    return link.searchParams.get("v");
  }
  const isPlayed = PLAYED.includes(host) && parts.length === 2 && PLAYS.includes(first ?? "");
  return isPlayed ? (second ?? null) : null;
}

function youtube(link: URL): string | null {
  const id = youtubeId(link);
  if (id === null || !YOUTUBE_ID.test(id)) return null;
  const asked = link.searchParams.get("t") ?? link.searchParams.get("start");
  const start = asked === null ? null : seconds(asked);
  return start === null ? id : `${id}?start=${start}`;
}

/** The number of a video, and the second id of one that is not listed, or `null` when it has none. */
function vimeoIds(link: URL): [id: string, unlisted: string | null] | null {
  const [host, parts] = [hostOf(link), partsOf(link)];
  const [first, second] = parts;
  if (first === undefined) return null;
  if (host === "vimeo.com" && parts.length === 1) return [first, link.searchParams.get("h")];
  if (host === "vimeo.com" && parts.length === 2) return [first, second ?? null];
  const isPlayer = host === "player.vimeo.com" && parts.length === 2 && first === "video";
  return isPlayer && second !== undefined ? [second, link.searchParams.get("h")] : null;
}

function vimeo(link: URL): string | null {
  const ids = vimeoIds(link);
  if (ids === null || !/^\d{1,12}$/.test(ids[0])) return null;
  const [id, unlisted] = ids;
  if (unlisted === null) return `${id}?dnt=1`;
  return isId(unlisted, 1, 40) ? `${id}?dnt=1&h=${unlisted}` : null;
}

/** A number as people write it, without an exponent. */
const PLAIN_NUMBER = /^-?(?:\d+\.?\d*|\.\d+)$/;

function number(text: string | undefined, most: number): number | null {
  if (text === undefined || text.length > 20 || !PLAIN_NUMBER.test(text)) return null;
  const value = Number(text);
  return Math.abs(value) <= most ? value : null;
}

/**
 * The part of the world that a map shows, `#map=15/52.3702/4.8952`, as the corners that the frame
 * wants. It shows about as much as the link does in a window of 640 by 480.
 */
function openstreetmap(link: URL): string | null {
  if (hostOf(link) !== "openstreetmap.org" || partsOf(link).length > 0) return null;
  const place = link.hash
    .slice(1)
    .split("&")
    .find((part) => part.startsWith("map="))
    ?.slice(4)
    .split("/");
  if (place?.length !== 3) return null;
  const [zoom, north, east] = [number(place[0], 19), number(place[1], 85), number(place[2], 180)];
  if (zoom === null || zoom < 0 || north === null || east === null) return null;
  const wide = (360 / 2 ** zoom) * 1.25;
  const high = wide * 0.75 * Math.cos(north * (Math.PI / 180));
  const [west, right] = [Math.max(east - wide, -180), Math.min(east + wide, 180)];
  const [south, top] = [Math.max(north - high, -85), Math.min(north + high, 85)];
  const corners = [west, south, right, top].map(places).join("%2C");
  const frame = `?bbox=${corners}&layer=mapnik`;
  const [lat, lon] = [link.searchParams.get("mlat"), link.searchParams.get("mlon")];
  if (lat === null || lon === null) return frame;
  const [markedLat, markedLon] = [number(lat, 85), number(lon, 180)] as const;
  return markedLat === null || markedLon === null
    ? frame
    : `${frame}&marker=${places(markedLat)}%2C${places(markedLon)}`;
}

function loom(link: URL): string | null {
  const [what, id, more] = partsOf(link);
  const isShared = hostOf(link) === "loom.com" && (what === "share" || what === "embed");
  return isShared && id !== undefined && more === undefined && isId(id, 32, 32) ? id : null;
}

const HEARD = ["track", "album", "playlist", "episode", "show", "artist"];

function spotify(link: URL): string | null {
  if (hostOf(link) !== "open.spotify.com") return null;
  const all = partsOf(link);
  const [what, id, more] = all[0]?.startsWith("intl-") ? all.slice(1) : all;
  const isHeard = what !== undefined && HEARD.includes(what);
  return isHeard && id !== undefined && more === undefined && isId(id, 22, 22)
    ? `${what}/${id}`
    : null;
}

/** What comes after the `source` of a site, for a link that leads to something of it. */
const RESTS = { youtube, vimeo, openstreetmap, loom, spotify } satisfies Record<
  EmbedKind,
  (link: URL) => string | null
>;

function parsed(href: string): URL | null {
  try {
    return new URL(href);
  } catch {
    return null;
  }
}

/**
 * What a link is shown as in a frame, or `null` for a link that no kind knows. The address of the
 * frame is the `source` of the kind and what was read out of the link piece by piece: ids whose
 * letters have been looked at, and numbers. Nothing of the link is passed on as it is, and nothing
 * else ever makes the address of a frame. It is the server's `embed_of`, held to the same examples.
 */
export function embedOf(href: string): Embed | null {
  const web = parseWebLink(href);
  const link = web === null ? null : parsed(web);
  if (link === null) return null;
  if (link.port !== "" || link.username !== "" || link.password !== "") return null;
  for (const kind of EMBED_KINDS) {
    const rest = RESTS[kind](link);
    if (rest !== null) return { kind, frame: `${SITES[kind].source}${rest}` };
  }
  return null;
}
