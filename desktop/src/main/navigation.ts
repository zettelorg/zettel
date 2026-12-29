/**
 * Where the window of a server may go. It shows that server and nothing else: every other address is for
 * the system's browser, or for nobody.
 *
 * There is one way out. Signing in through a provider (OpenID Connect) sends the whole page to the provider
 * and comes back, and in the system's browser it would end in another cookie jar. So when the server itself
 * has just answered `POST /api/auth/sso/{provider}/start`, the window may leave once, for an address of
 * `https`. A page of the provider gets none of what the shell gives a page of the server: that is decided
 * by the address of whoever asks, each time.
 */
import { ServerPath } from "../shared/bridge.ts";
import { ExternalLink } from "../shared/links.ts";

import { isLoopback, type ServerAddress } from "./server.ts";

/** Where the window is, as far as leaving the server goes. */
export type Journey =
  /** Nowhere yet: the first page of the window is on its way. */
  | "nowhere"
  /** On the server. */
  | "home"
  /** On the server, which has begun a sign-in at a provider: the next address may be the provider's. */
  | "armed"
  /** At the provider, until it sends the window back. */
  | "away";

/** What becomes of a navigation. */
export type Step =
  /** It happens in the window. */
  | { readonly kind: "stay" }
  /** It is stopped, and the address is opened in the system's browser. */
  | { readonly kind: "outside"; readonly link: ExternalLink }
  /** There is no new window, and the main window of the server shows the page instead. */
  | { readonly kind: "inside"; readonly at: ServerPath }
  /** It is stopped, and that is all. */
  | { readonly kind: "nothing" }
  /** It is stopped before the window has shown anything, so the window has nothing to show. */
  | { readonly kind: "lost" };

const STAY: Step = { kind: "stay" };
const NOTHING: Step = { kind: "nothing" };
const LOST: Step = { kind: "lost" };

/** The path that begins a sign-in at a provider, as `crates/server/src/sso/start.rs` has it. */
const START = /^\/api\/auth\/sso\/[^/]+\/start$/;
/** `end_current_session` of the server. */
export const SIGN_OUT = "/api/auth/logout";

/** Whether the server has just said where to send the browser for a sign-in. */
export function beginsSignIn(
  request: { readonly method: string; readonly statusCode: number; readonly url: string },
  server: ServerAddress,
): boolean {
  if (request.method !== "POST" || request.statusCode !== 200 || !server.holds(request.url)) {
    return false;
  }
  return START.test(new URL(request.url).pathname);
}

/**
 * Whether the server has just signed somebody out. A sign-in at a provider happened in this window, so
 * what the provider remembers is in the app too, and has to go with it: the page for signing out there
 * opens in the system's browser, which ends nothing in here.
 */
export function endsSession(
  request: { readonly method: string; readonly statusCode: number; readonly url: string },
  server: ServerAddress,
): boolean {
  if (request.method !== "POST" || request.statusCode !== 204 || !server.holds(request.url)) {
    return false;
  }
  return new URL(request.url).pathname === SIGN_OUT;
}

/** An address that a provider may have: `https`, or `http` on this machine, as the web app has it. */
function ofProvider(target: string): boolean {
  if (!URL.canParse(target)) return false;
  const { protocol, hostname } = new URL(target);
  return protocol === "https:" || (protocol === "http:" && isLoopback(hostname));
}

function outside(target: string): Step {
  const link = ExternalLink.read(target);
  return link === null ? NOTHING : { kind: "outside", link };
}

/** What becomes of the window's own page going to `target`. */
export function decide(target: string, server: ServerAddress, journey: Journey): Step {
  if (server.holds(target)) return STAY;
  switch (journey) {
    // The server answers its first page with another place. Nobody pressed a link, so nothing is opened
    // in the system's browser either: a start of the app that opens a browser would be a surprise.
    case "nowhere":
      return LOST;
    case "home":
      return outside(target);
    case "armed":
    case "away":
      return ofProvider(target) ? STAY : outside(target);
  }
}

/**
 * What becomes of a page asking for a new window: there is never one. "Open in a new tab" for a page of
 * the server shows that page in the main window, and any other address is for the system's browser.
 */
export function decideNewWindow(target: string, server: ServerAddress, journey: Journey): Step {
  if (journey === "away" || !server.holds(target)) return outside(target);
  const { pathname, search, hash } = new URL(target);
  const at = ServerPath.read(`${pathname}${search}${hash}`, server.origin);
  return at === null ? NOTHING : { kind: "inside", at };
}

/** Where the window is once a page has been loaded into it. */
export function arrivedAt(address: string, server: ServerAddress): Journey {
  return server.holds(address) ? "home" : "away";
}
