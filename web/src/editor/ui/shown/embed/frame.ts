import { type EmbedKind, type Referrer, SITES } from "./sites";

/**
 * What a frame of another site may do here. It runs its scripts with its own origin, which is never
 * ours, and opens links in tabs of their own. It cannot take this tab elsewhere, send a form, or
 * open a dialog of the browser. The server's `Content-Security-Policy` allows no other frame.
 */
export const SANDBOX =
  "allow-scripts allow-same-origin allow-popups allow-popups-to-escape-sandbox";

/**
 * What each player is allowed beside that, and nothing more: the camera, the microphone, the place
 * and the clipboard stay with the page. Each row is what the player was seen to need, in a frame
 * like ours (`docs/embeds.md` has what was tried). A video fills the screen when asked. Vimeo
 * plays nothing unless it may play what is protected against copying, and Spotify plays whole
 * songs that way for a listener who is signed in there. YouTube plays its videos without that,
 * and a map needs nothing.
 */
export const ALLOWS: Record<EmbedKind, string | undefined> = {
  youtube: "fullscreen",
  vimeo: "fullscreen; encrypted-media",
  openstreetmap: undefined,
  loom: "fullscreen",
  spotify: "encrypted-media",
};

/** How the browser is told what a site learns of the page around its frame. */
export const REFERRERS = {
  nothing: "no-referrer",
  // The address of the server, never that of the page.
  server: "origin",
} as const satisfies Record<Referrer, string>;

export type Shape = "video" | "map" | "player";

/** The room a frame gets, which is kept before it is there. */
export const SHAPES: Record<EmbedKind, Shape> = {
  youtube: "video",
  vimeo: "video",
  openstreetmap: "map",
  loom: "video",
  spotify: "player",
};

/** What the reader is offered to see. */
export const WHAT: Record<Shape, string> = { video: "video", map: "map", player: "player" };

const hostOf = (origin: string): string => origin.replace(/^https:\/\//, "");

/**
 * What showing it tells the other site, said before anything of that site is loaded. A site learns
 * where its frame is shown whatever it is told: a browser gives the frame the address of the page
 * around it, or at least that of the server.
 */
export function tells(kind: EmbedKind): string {
  const { name, origin } = SITES[kind];
  return `It is loaded from ${hostOf(origin)}. ${name} then gets your internet address, and learns that you opened it on this server.`;
}
