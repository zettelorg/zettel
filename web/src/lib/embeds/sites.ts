/**
 * The sites that a page can show something of, in a frame. The server has the one list of them
 * (`EmbedKind` in `crates/doc`), allows frames of exactly their addresses, and writes the list and
 * examples of their links into `embeds.json`, which this table and `embedOf` are tested with. A new
 * kind is a row there first.
 */
export const EMBED_KINDS = ["youtube", "vimeo", "openstreetmap", "loom", "spotify"] as const;

export type EmbedKind = (typeof EMBED_KINDS)[number];

/** What the site is told of the page that the frame is on: nothing, or the address of this server. */
export type Referrer = "nothing" | "server";

export interface EmbedSite {
  /** What people call it. */
  name: string;
  origin: string;
  /** What the address of every frame of it begins with. Nothing else may be in a frame. */
  source: string;
  referrer: Referrer;
}

export const SITES = {
  youtube: {
    name: "YouTube",
    origin: "https://www.youtube-nocookie.com",
    source: "https://www.youtube-nocookie.com/embed/",
    referrer: "server",
  },
  vimeo: {
    name: "Vimeo",
    origin: "https://player.vimeo.com",
    source: "https://player.vimeo.com/video/",
    referrer: "nothing",
  },
  openstreetmap: {
    name: "OpenStreetMap",
    origin: "https://www.openstreetmap.org",
    source: "https://www.openstreetmap.org/export/embed.html",
    referrer: "nothing",
  },
  loom: {
    name: "Loom",
    origin: "https://www.loom.com",
    source: "https://www.loom.com/embed/",
    referrer: "nothing",
  },
  spotify: {
    name: "Spotify",
    origin: "https://open.spotify.com",
    source: "https://open.spotify.com/embed/",
    referrer: "nothing",
  },
} as const satisfies Record<EmbedKind, EmbedSite>;
