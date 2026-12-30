import { useMutation, useQuery } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";

import { behaviourOf, errorCode } from "@/api/errors";
import { problemOf, type OwnWords } from "@/api/form-problem";
import { request } from "@/api/request";
import { signInMethodsQuery } from "@/api/sign-in-methods";
import type { ApiErrorCode, ProviderKey, ProviderName, StartSso } from "@/api/types";

import { useBrowserTrip } from "./browser-trip";
import { leaveForProvider, stopLeaving, type Leaving } from "./leave";
import { ProviderAddress } from "./provider-address";

/** What the sign-in page offers, which the first code of a page has asked for already. */
export function useSignInMethods() {
  return useQuery(signInMethodsQuery);
}

/** One trip to a provider. */
export interface Departure {
  provider: ProviderKey;
  /** What people call the provider, for the sentence about a trip that failed. */
  name: ProviderName;
  purpose: StartSso;
  how: Leaving;
  /** Also in the desktop app: in this window, and not in the browser of the system. */
  inWindow?: true;
  /** Runs once the address is there and the page is about to go: the moment to forget a password. */
  beforeLeaving?: () => void;
}

/** `refused`: the server named an address this page does not open. */
type Outcome = "left" | "stayed" | "refused" | "in_browser";

/** What an invite that no longer works says, wherever it turns up. */
export const inviteOver =
  "This invite no longer works: it was used, revoked or has expired. Ask for a new one.";

/**
 * This feature's own words for what a start is refused with, which name the provider. Any other
 * refusal is said in the server's words, and a 429 with how long to wait.
 */
const ownWords = (name: ProviderName): OwnWords => ({
  not_found: `This server no longer signs people in through ${name}. Reload the page to see what it offers now.`,
  conflict: `This account is already connected to ${name}. Use “Continue with ${name}” to sign in.`,
  link_invalid: inviteOver,
  invalid_credentials:
    "That email address and password no longer match. Type them again, then try once more.",
  unavailable: `Right now ${name} does not answer. Try again in a moment, or sign in another way if you have one.`,
});

const refusedAddress = (name: ProviderName) =>
  `The server named something that is not a safe address for ${name}, so nothing was opened. Tell an admin of this server.`;

/**
 * One sentence about a start that failed, for next to its button. `null` for a session that has
 * ended: that is the sign-in dialog's to say.
 */
function refusalText(error: unknown, name: ProviderName): string | null {
  if (behaviourOf(error) === "sign_in") return null;
  return problemOf(error, { inputs: {}, own: ownWords(name) })?.message ?? null;
}

/**
 * Where a trip stands. `over`: it ended without leaving. `failure` is the sentence for next to the
 * button, or `null` when a session has ended, which the sign-in dialog says. `refusal` is the
 * server's code, for a page that has more to say about it.
 */
type Trip =
  | { state: "ready" }
  | { state: "asking" | "leaving"; provider: ProviderKey }
  | { state: "over"; failure: string | null; refusal: ApiErrorCode | null };

const ready: Trip = { state: "ready" };

/** What the mutation is given: who is asked, and which attempt this is. Never what is sent. */
interface Asked extends Pick<Departure, "provider" | "name"> {
  attempt: number;
}

/**
 * Starts a sign-in at a provider and leaves for it. `busyWith` names the provider from the click
 * until the page is gone, so nothing starts twice. `tried` says that an attempt has ended without
 * leaving, whatever it ended with.
 */
export function useStartSso() {
  const [trip, setTrip] = useState<Trip>(ready);
  // Counts the starts and the calls of `stay`, so that an answer knows whether it is still wanted.
  const wanted = useRef(0);
  // What the request sends. It can hold a password, so it is kept here and handed over once:
  // what a mutation is given stays in the cache of requests, where other code can read it.
  const cargo = useRef<Omit<Departure, "provider" | "name"> | null>(null);
  const browser = useBrowserTrip();
  const shown = useRef(false);
  useEffect(() => {
    shown.current = true;
    return () => {
      shown.current = false;
    };
  }, []);

  const { mutate, reset } = useMutation({
    mutationFn: async ({ provider, name, attempt }: Asked): Promise<Outcome> => {
      const sent = cargo.current;
      cargo.current = null;
      if (sent === null) return "stayed";
      const input = { path: { provider }, body: sent.purpose };
      const { url } = await request("POST /api/auth/sso/{provider}/start", input);
      // Whoever has left the screen does not leave the app as well, or have a browser opened.
      if (wanted.current !== attempt || !shown.current) return "stayed";
      if (browser.takes(sent)) {
        browser.go({ provider, name }, sent.purpose);
        return "in_browser";
      }
      const to = ProviderAddress.read(url);
      if (to === null) return "refused";
      sent.beforeLeaving?.();
      leaveForProvider(to, sent.how);
      return "left";
    },
    onSuccess: (outcome, { provider, name }) => {
      const after = {
        left: { state: "leaving", provider },
        refused: { state: "over", failure: refusedAddress(name), refusal: null },
        // The person said so, and the page shows it already.
        stayed: null,
        in_browser: ready,
      } as const satisfies Record<Outcome, Trip | null>;
      const next = after[outcome];
      if (next !== null) setTrip(next);
    },
    onError: (error, { name, attempt }) => {
      // The person said to stay meanwhile: what became of the attempt is nothing to them.
      if (wanted.current !== attempt) return;
      setTrip({ state: "over", failure: refusalText(error, name), refusal: errorCode(error) });
    },
    // Nothing of a request outlives it.
    onSettled: () => {
      reset();
    },
    gcTime: 0,
    // Said next to the button, where the person is looking.
    meta: { handles: "form" },
  });

  // Back can bring this page out of the browser's memory as it was when it left: still leaving.
  useEffect(() => {
    const comeBack = ({ persisted }: PageTransitionEvent) => {
      if (!persisted) return;
      setTrip((now) =>
        now.state === "leaving" ? { state: "over", failure: null, refusal: null } : now,
      );
    };
    window.addEventListener("pageshow", comeBack);
    return () => {
      window.removeEventListener("pageshow", comeBack);
    };
  }, []);

  const over = trip.state === "over" ? trip : null;
  const busyWith = trip.state === "asking" || trip.state === "leaving" ? trip.provider : null;
  return {
    busyWith,
    tried: over !== null,
    refusal: over?.refusal ?? null,
    failure: over?.failure ?? null,
    /** The person is to go on in the browser of the system: in the desktop app alone. */
    inBrowser: browser.trip,
    start: ({ provider, name, ...rest }: Departure): void => {
      if (busyWith !== null) return;
      if (browser.takesAtOnce(rest)) {
        setTrip(ready);
        browser.go({ provider, name }, rest.purpose);
        return;
      }
      browser.forget();
      cargo.current = rest;
      setTrip({ state: "asking", provider });
      mutate({ provider, name, attempt: (wanted.current += 1) });
    },
    /** The person wants to stay: an answer on its way is ignored, a page on its way is called off. */
    stay: (): void => {
      wanted.current += 1;
      cargo.current = null;
      if (trip.state === "leaving") stopLeaving();
      setTrip(ready);
    },
  };
}
