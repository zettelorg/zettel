/**
 * What a page of the server asks for when it wants somebody to sign in through the browser of the system.
 *
 * There is no member of the bridge for it. The page goes to an address of its server that the app knows,
 * the app stops that, and goes on in the browser. A server that does not know this never sends its page
 * there, and the sign-in at its provider stays in the window (`navigation.ts`). An app that does not know
 * it lets the page go there, and what the server shows at that address signs in in the window as well.
 */
import { ServerPath } from "../../shared/bridge.ts";
import { ExternalLink } from "../../shared/links.ts";

import type { ServerAddress } from "../server.ts";

/** The address that a page goes to, and the page that the browser is given: the same one, with more on it. */
export const START = "/app-sign-in";
/** The address that a page goes to when the person does not want to wait for the browser any more. */
export const STOP = "/app-sign-in/stop";

/** What the person is wanted at the provider for, as the server has it (`AppSignInPurpose`). */
export const PURPOSES = ["sign_in", "again", "link"] as const;
export type Purpose = (typeof PURPOSES)[number];

/** The name of a provider, as the server has it (`ProviderKey`). */
const A_PROVIDER = /^[a-z][a-z0-9-]{0,31}$/;

/** What the browser gets to know of the app: none of it is a secret of the app. */
export interface Offer {
  /** The hash of what only the app has, in hex digits. */
  readonly challenge: string;
  /** What the app knows its answer by. */
  readonly state: string;
  /** Where it listens. */
  readonly port: number;
}

/** How a sign-in ended, as the app sends its window on. */
export type End =
  | { readonly kind: "signed_in" }
  /** The server asks the page whether to connect the account. */
  | { readonly kind: "asked" }
  /** `why` is a word of the server (`SsoFailure`), which its sign-in page has a sentence for. */
  | { readonly kind: "refused"; readonly why: string };

/** The words for what ends in the app itself. The server has them, too. */
export const TOOK_TOO_LONG: End = { kind: "refused", why: "expired" };
/** The page says for a word that it does not know that it cannot say why. */
export const NOBODY_KNOWS: End = { kind: "refused", why: "unknown" };

const A_WORD = /^[a-z_]{1,40}$/;

/** A word that somebody else says, as far as it may stand in an address of the server. */
export function refusedFor(why: string): End {
  return A_WORD.test(why) ? { kind: "refused", why } : NOBODY_KNOWS;
}

/** A sign-in that a page of the server asks for. Only `read` makes one. */
export class SignInRequest {
  readonly #origin: string;
  readonly #provider: string;
  readonly purpose: Purpose;
  /** Where the window goes once somebody is signed in, without a place in the page: a page is loaded anew. */
  readonly #next: ServerPath;

  private constructor(origin: string, provider: string, purpose: Purpose, next: ServerPath) {
    this.#origin = origin;
    this.#provider = provider;
    this.purpose = purpose;
    this.#next = next;
  }

  /** Reads the address that a page goes to. `null` for every other, and for one that does not say all. */
  static read(target: string, server: ServerAddress): SignInRequest | null {
    if (!server.holds(target)) return null;
    const { pathname, searchParams } = new URL(target);
    const provider = searchParams.get("provider") ?? "";
    const purpose = PURPOSES.find((word) => word === searchParams.get("purpose"));
    const next = ServerPath.read(searchParams.get("next") ?? "/", server.origin);
    if (pathname !== START || purpose === undefined || next === null) return null;
    if (!A_PROVIDER.test(provider)) return null;
    const without = ServerPath.read(next.path.replace(/#.*$/s, ""), server.origin);
    return without === null ? null : new SignInRequest(server.origin, provider, purpose, without);
  }

  /** Whether this is the same sign-in, for somebody who only wants the browser to be opened once more. */
  is(other: SignInRequest): boolean {
    return (
      this.#origin === other.#origin &&
      this.#provider === other.#provider &&
      this.purpose === other.purpose &&
      this.#next.path === other.#next.path
    );
  }

  /** The page of the server for the browser of the system. */
  inBrowser({ challenge, state, port }: Offer): ExternalLink | null {
    const search = new URLSearchParams({
      provider: this.#provider,
      purpose: this.purpose,
      challenge,
      state,
      port: String(port),
    });
    return ExternalLink.read(`${this.#origin}${START}?${search.toString()}`);
  }

  /** Where the window of the app goes when this is over. */
  after(end: End): ServerPath | null {
    return ServerPath.read(this.#pathAfter(end), this.#origin);
  }

  #pathAfter(end: End): string {
    switch (end.kind) {
      case "signed_in":
        return this.#next.path;
      case "asked":
        return "/connect";
      case "refused": {
        if (this.purpose === "link") return `/account/security?sso=${end.why}`;
        const search = new URLSearchParams({ sso: end.why, next: this.#next.path });
        return `/login?${search.toString()}`;
      }
    }
  }
}

/** Whether a page says at this address that nobody waits any more. */
export function isStop(target: string, server: ServerAddress): boolean {
  return server.holds(target) && new URL(target).pathname === STOP;
}

/** Whether an address of the server is for the app alone, and never for its window. */
export function isForTheApp(target: string, server: ServerAddress): boolean {
  if (!server.holds(target)) return false;
  const { pathname } = new URL(target);
  return pathname === START || pathname === STOP;
}
