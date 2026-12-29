/**
 * What a page may ask the browser for. Everything is refused but what is named here:
 *
 * - `fullscreen`, for anybody in the window while the window shows its server: a video in a frame fills
 *   the screen, and Escape ends it. Not while the window is at another place, for a sign-in: there the
 *   title of the window is all that says whose page it is, and a page that fills the screen has none.
 * - writing to the clipboard, for the server's own page: "Copy link" and the like. Reading it stays
 *   refused. Pasting with the keyboard is no permission, and works.
 *
 * Notifications are not on the list. They are the shell's: a page asks for one through the bridge.
 * Camera, microphone, screen, place, devices and whatever a browser adds later are refused.
 */
import type { ServerAddress } from "./server.ts";

const ON_THE_SERVER: ReadonlySet<string> = new Set(["fullscreen"]);
const FOR_THE_SERVER: ReadonlySet<string> = new Set(["clipboard-sanitized-write"]);

/** Who asks: the address, and whether it is the page of the window itself and not a frame in it. */
export interface Asking {
  readonly address: string | null;
  readonly topFrame: boolean;
  /** Whether the window that it is in shows a page of its server now. Not known is no. */
  readonly onServer: boolean;
}

export function allowed(permission: string, asking: Asking, server: ServerAddress): boolean {
  if (ON_THE_SERVER.has(permission)) return asking.onServer;
  if (!FOR_THE_SERVER.has(permission) || !asking.topFrame || asking.address === null) return false;
  return server.holds(asking.address);
}

/** Whether a page may save this to the disk: a file of the server, or one that its page has made. */
export function mayDownload(address: string, server: ServerAddress): boolean {
  return server.holds(address) || address.startsWith(`blob:${server.origin}/`);
}
