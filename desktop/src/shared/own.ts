/**
 * Whether a document is the chosen server's own page. Such a page gets what the shell gives to nobody
 * else, and that is asked in two places: in the page's process before the page runs (`preload/bridge.ts`),
 * and in the main process for every message and every word of the server that opens a way
 * (`main/sender.ts`). Both go by this one rule.
 *
 * It goes by the security origin of the document, and not by its address alone. A server can serve a
 * document at one of its addresses in an origin of its own (`Content-Security-Policy: sandbox`), which is
 * how it keeps what a member wrote away from its session: that document is not the server's page. The
 * address is asked too, because a page that the server's page put together (`blob:`) has the origin of the
 * server, and so has `about:blank`.
 */

/** A document, as the browser itself tells of it. */
export interface Told {
  /** Whether it is the page of the window, and not a frame in it. */
  readonly top: boolean;
  /** Its security origin, as text: `null` for one that shares nothing with anybody. */
  readonly origin: string;
  readonly address: string;
}

/** Whether an address is a page of the server with this origin: `http` or `https`, there and nowhere else. */
export function holds(server: string, address: string): boolean {
  if (!URL.canParse(address)) return false;
  const { protocol, origin } = new URL(address);
  return (protocol === "http:" || protocol === "https:") && origin === server;
}

export function isOwnPage(told: Told, server: string): boolean {
  return told.top && told.origin === server && holds(server, told.address);
}
