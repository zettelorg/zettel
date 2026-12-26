import { queryOptions, useMutation, useQuery } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";

import { ApiError, errorCode, errorMessage } from "@/api/errors";
import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { ApiErrorCode, ProviderKey, ProviderName, StartSso } from "@/api/types";

import { leaveForProvider, stopLeaving, type Leaving } from "./leave";
import { ProviderAddress } from "./provider-address";

/**
 * What the sign-in page offers: whose password works, and the providers. The server answers from
 * its settings without asking the provider, so this is as fast as any other request. Whoever uses
 * it shows a failure itself, and still offers the password form.
 */
export const signInMethodsQuery = queryOptions({
  queryKey: keys.signInMethods,
  queryFn: ({ signal }) => request("GET /api/auth/methods", {}, signal),
  // It changes only when the server is started with other settings.
  staleTime: 60_000,
  // A second try would hold back the password form, which needs none of this.
  retry: false,
  meta: { handles: "all" },
});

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
  /** Runs once the address is there and the page is about to go: the moment to forget a password. */
  beforeLeaving?: () => void;
}

/** `refused`: the server named an address this page does not open. */
type Outcome = "left" | "stayed" | "refused";

/** What an invite that no longer works says, wherever it turns up. */
export const inviteOver =
  "This invite no longer works: it was used, revoked or has expired. Ask for a new one.";

function waitText(error: unknown): string {
  const seconds = error instanceof ApiError ? error.retryAfter : null;
  const wait = seconds === null ? "a moment" : `${seconds} seconds`;
  return `Too many attempts. Wait ${wait}, then try again.`;
}

/** The refusals of a start that are explained next to its button, in words that name the provider. */
const refusals = {
  bad_request: (_name, error) => errorMessage(error),
  not_found: (name) =>
    `This server no longer signs people in through ${name}. Reload the page to see what it offers now.`,
  conflict: (name) =>
    `This account is already connected to ${name}. Use “Continue with ${name}” to sign in.`,
  link_invalid: () => inviteOver,
  rate_limited: (_name, error) => waitText(error),
  invalid_credentials: () =>
    "That email address and password no longer match. Type them again, then try once more.",
  unavailable: (name) =>
    `Right now ${name} does not answer. Try again in a moment, or sign in another way if you have one.`,
} as const satisfies Partial<Record<ApiErrorCode, (name: ProviderName, error: unknown) => string>>;

/** The same codes, for the mutation: no toast and no dialog comes on top of what is said here. */
const explained = [
  "bad_request",
  "not_found",
  "conflict",
  "link_invalid",
  "rate_limited",
  "invalid_credentials",
  "unavailable",
] as const satisfies readonly (keyof typeof refusals)[];

const refusedAddress = (name: ProviderName) =>
  `The server named something that is not a safe address for ${name}, so nothing was opened. Tell an admin of this server.`;

/** One sentence about a start the server refused, if it is one of those explained here. */
function refusalText(error: unknown, name: ProviderName): string | null {
  const code = errorCode(error);
  const own = explained.find((one) => one === code);
  return own === undefined ? null : refusals[own](name, error);
}

/**
 * Where a trip stands. `over`: it ended without leaving. `failure` is the sentence for next to the
 * button, or `null` when the app says it as everywhere else: a session that ended, a server that
 * is down. `refusal` is the server's code, for a page that has more to say about it.
 */
type Trip =
  | { state: "ready" }
  | { state: "asking" | "leaving"; provider: ProviderKey }
  | { state: "over"; failure: string | null; refusal: ApiErrorCode | null };

const ready: Trip = { state: "ready" };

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
  const cargo = useRef<Pick<Departure, "purpose" | "how" | "beforeLeaving"> | null>(null);

  const { mutate, reset } = useMutation({
    mutationFn: async ({ provider }: Pick<Departure, "provider" | "name">): Promise<Outcome> => {
      const mine = (wanted.current += 1);
      const sent = cargo.current;
      cargo.current = null;
      if (sent === null) return "stayed";
      const input = { path: { provider }, body: sent.purpose };
      const { url } = await request("POST /api/auth/sso/{provider}/start", input);
      if (wanted.current !== mine) return "stayed";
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
      } as const satisfies Record<Outcome, Trip | null>;
      const next = after[outcome];
      if (next !== null) setTrip(next);
    },
    onError: (error, { name }) => {
      setTrip({ state: "over", failure: refusalText(error, name), refusal: errorCode(error) });
    },
    // Nothing of a request outlives it.
    onSettled: () => {
      reset();
    },
    gcTime: 0,
    meta: { handles: explained },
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
    start: ({ provider, name, ...rest }: Departure): void => {
      if (busyWith !== null) return;
      cargo.current = rest;
      setTrip({ state: "asking", provider });
      mutate({ provider, name });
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
