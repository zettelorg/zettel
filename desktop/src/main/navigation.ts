/**
 * Where the window of a server may go. It shows that server and nothing else: every other address is for
 * the system's browser, or for nobody.
 *
 * Signing in through a provider (OpenID Connect) happens in the system's browser, where the server can do
 * that. Its page then goes to an address that is for the app, which no window ever shows: the app goes on
 * from there (`sign-in/`).
 *
 * For every other server, and for what such a server leaves in the window, there is one way out. The whole
 * page goes to the provider and comes back. So when the server has
 * answered `POST /api/auth/sso/{provider}/start` to its own page, the next navigation that this page begins
 * may leave, for an address of `https`. The word of the server is for that one navigation: it is handed to
 * it (`leaving`), and is gone with it, however it ends. Nothing here knows a clock.
 *
 * A page of the provider gets none of what the shell gives a page of the server: that is decided by the
 * origin of whoever asks, each time (`shared/own.ts`).
 *
 * No address is left unjudged. The browser asks about most navigations before they happen, and about some
 * it does not (`about:blank`). So where the window has arrived is judged as well, and a window that is
 * where it may not be is taken home.
 */
import { ExternalLink } from "../shared/links.ts";

import { isLoopback, type ServerAddress } from "./server.ts";
import { isForTheApp, isStop, SignInRequest } from "./sign-in/request.ts";

/** Where the window is, as far as leaving the server goes. */
export type Journey =
  /** Nowhere yet: the first page of the window is on its way. */
  | "nowhere"
  /** On the server. */
  | "home"
  /** On the server, which has told its page where a sign-in begins: the page's next navigation may leave. */
  | "armed"
  /** On the server still, while that one navigation is on its way to the provider. */
  | "leaving"
  /** At the provider, until it sends the window back. */
  | "away";

/** What becomes of a navigation. */
export type Step =
  /** It happens in the window. */
  | { readonly kind: "stay" }
  /** It is stopped, and the address is for the system's browser. */
  | { readonly kind: "outside"; readonly link: ExternalLink }
  /** It is stopped, and the person signs in in the system's browser. */
  | { readonly kind: "sign_in"; readonly request: SignInRequest }
  /** It is stopped, and nobody waits for the system's browser any more. */
  | { readonly kind: "no_sign_in" }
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

/** What becomes of an address of the server that is for the app: its own page asks for a sign-in with it. */
function forTheApp(target: string, server: ServerAddress, by: Asker): Step {
  const request = by === "frame" ? null : SignInRequest.read(target, server);
  return request === null ? NOTHING : { kind: "sign_in", request };
}

/**
 * The server has told its own page where a sign-in begins. Before the window has a page of the server,
 * and at another place, there is no such page to tell.
 */
export function told(journey: Journey): Journey {
  return journey === "nowhere" || journey === "away" ? journey : "armed";
}

/** What becomes of a navigation, and where the window is from then on. */
export interface Verdict {
  readonly step: Step;
  readonly then: Journey;
}

/** Who does something in a window that is known to be one of the two: its own page, or a frame in that page. */
export type Asker = "page" | "frame";

/**
 * Something in the window begins a navigation of it to `target`. The word of the server is for its own
 * page: that page's next navigation uses it up, whatever the address is, and so it does a navigation that
 * was leaving. A frame has no such word, and takes none away: it is answered as if there were none.
 */
export function asks(target: string, server: ServerAddress, journey: Journey, by: Asker): Verdict {
  if (by === "frame" && journey === "armed") {
    return { step: asks(target, server, "home", by).step, then: journey };
  }
  const then = journey === "armed" || journey === "leaving" ? "home" : journey;
  // Only a page of the server has such a word for the app. One of a provider goes there as anywhere.
  if (showsServer(journey) && isForTheApp(target, server)) {
    return { step: forTheApp(target, server, by), then };
  }
  if (server.holds(target)) return { step: STAY, then };
  switch (journey) {
    // The server answers its first page with another place. Nobody pressed a link, so nothing is opened
    // in the system's browser either: a start of the app that opens a browser would be a surprise.
    case "nowhere":
      return { step: LOST, then };
    case "home":
    case "leaving":
      return { step: outside(target), then };
    case "armed":
      return ofProvider(target) ? { step: STAY, then: "leaving" } : { step: outside(target), then };
    case "away":
      return { step: ofProvider(target) ? STAY : outside(target), then };
  }
}

/**
 * A server sends a navigation on to `target`. That changes nothing about where the window is. The word of
 * the server is not for this: it is for a navigation that the page begins, and such a one carries it as
 * `leaving`.
 */
export function sentOn(target: string, server: ServerAddress, journey: Journey): Step {
  if (server.holds(target)) return STAY;
  switch (journey) {
    case "nowhere":
      return LOST;
    case "home":
    case "armed":
      return outside(target);
    case "leaving":
    case "away":
      return ofProvider(target) ? STAY : outside(target);
  }
}

/**
 * What becomes of a page asking for a new window: there is never one. An address of another place is for
 * the system's browser. One of the server is for nobody: the shell cannot tell which frame asked, and a
 * page that the shell loaded for a frame would be asked for as by the person, with the cookies of the
 * session.
 *
 * The one word for the app that comes this way is that nobody waits for the system's browser. A page that
 * holds something unsaved can say it like this without going anywhere. A frame can say it as well: it ends a
 * sign-in with that, which the person begins again, and gets nothing.
 */
export function asksForWindow(target: string, server: ServerAddress): Step {
  if (isStop(target, server)) return { kind: "no_sign_in" };
  return server.holds(target) ? NOTHING : outside(target);
}

/** A navigation of the window has begun, whoever began it: one that was leaving is no longer what happens. */
export function begun(journey: Journey): Journey {
  return journey === "leaving" ? "home" : journey;
}

/** The page went on within itself, so a sign-in that was begun is not what comes next. */
export function moved(journey: Journey): Journey {
  return journey === "armed" || journey === "leaving" ? "home" : journey;
}

/**
 * The person pressed something in the window. A word of the server that its page has not used by then is
 * for a sign-in that the person is no longer waiting for: the page asked, and did not go. A navigation that
 * is on its way with the word is not ended by this.
 */
export function pressed(journey: Journey): Journey {
  return journey === "armed" ? "home" : journey;
}

/** The window has stopped loading: a navigation that was leaving has ended without a page. */
export function stopped(journey: Journey): Journey {
  return journey === "leaving" ? "home" : journey;
}

/** Where the window is once a page has been loaded into it. */
export type Arrival =
  | "home"
  | "away"
  /** At an address that nothing let it go to. The window is taken home. */
  | "astray"
  /** The same, as the first page of the window: it has nothing to show. */
  | "lost";

export function arrivedAt(address: string, server: ServerAddress, journey: Journey): Arrival {
  if (server.holds(address)) return "home";
  const letOut = journey === "leaving" || journey === "away";
  if (letOut && ofProvider(address)) return "away";
  return journey === "nowhere" ? "lost" : "astray";
}

/** Whether the window shows a page of its server, and not another place or nothing yet. */
export function showsServer(journey: Journey): boolean {
  switch (journey) {
    case "home":
    case "armed":
    case "leaving":
      return true;
    case "nowhere":
    case "away":
      return false;
  }
}

/**
 * The title of a window that is at another place: that it is not the server, and then whose page it is, in
 * the letters that the address really has. Never what that page calls itself. The warning comes first: a
 * title is cut at its end, and a long host would take words behind it out of sight. `null` on the server,
 * where the page names itself.
 */
export function titleAt(journey: Journey, address: string): string | null {
  if (journey !== "away") return null;
  const host = URL.canParse(address) ? new URL(address).host : "";
  return `Not your Zettel server · ${host === "" ? "another place" : host}`;
}
