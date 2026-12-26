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

function failureText(
  error: unknown,
  outcome: Outcome | undefined,
  name: ProviderName,
): string | null {
  if (outcome === "refused") {
    return `The server named something that is not a safe address for ${name}, so nothing was opened. Tell an admin of this server.`;
  }
  const code = errorCode(error);
  const own = explained.find((one) => one === code);
  return own === undefined ? null : refusals[own](name, error);
}

/**
 * Starts a sign-in at a provider and leaves for it. `busyWith` names the provider from the click
 * until the page is gone, so nothing starts twice. `failure` is one sentence for next to the
 * button, or `null`: a session that ended, or a server that is down, is said by the app as
 * everywhere else. `tried` says that an attempt has ended one way or another.
 */
export function useStartSso() {
  // Counts the starts and the calls of `stay`, so that an answer knows whether it is still wanted.
  const wanted = useRef(0);
  const [returned, setReturned] = useState(false);
  const { mutate, reset, data, error, variables, status } = useMutation({
    mutationFn: async ({ provider, purpose, how, beforeLeaving }: Departure): Promise<Outcome> => {
      const mine = (wanted.current += 1);
      const input = { path: { provider }, body: purpose };
      const { url } = await request("POST /api/auth/sso/{provider}/start", input);
      if (wanted.current !== mine) return "stayed";
      const to = ProviderAddress.read(url);
      if (to === null) return "refused";
      beforeLeaving?.();
      leaveForProvider(to, how);
      return "left";
    },
    meta: { handles: explained },
  });

  // Back can bring this page out of the browser's memory as it was when it left: still busy.
  useEffect(() => {
    const comeBack = ({ persisted }: PageTransitionEvent) => {
      if (persisted) setReturned(true);
    };
    window.addEventListener("pageshow", comeBack);
    return () => {
      window.removeEventListener("pageshow", comeBack);
    };
  }, []);

  const leaving = data === "left" && !returned;
  const busy = status === "pending" || leaving;
  return {
    busyWith: busy ? variables.provider : null,
    tried: status !== "idle" && !busy,
    /** The code the server refused the last start with, for a page that has more to say about it. */
    refusal: errorCode(error),
    failure: variables === undefined ? null : failureText(error, data, variables.name),
    start: (departure: Departure): void => {
      if (busy) return;
      setReturned(false);
      mutate(departure);
    },
    /** The person wants to stay: an answer on its way is ignored, a page on its way is called off. */
    stay: (): void => {
      wanted.current += 1;
      if (leaving) stopLeaving();
      reset();
    },
  };
}
