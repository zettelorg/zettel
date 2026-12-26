import type { ProviderName, SignInMethods, SsoProvider } from "@/api/types";

import { useSlow } from "./use-reveal";
import { useSignInMethods } from "./use-sign-in-methods";

/**
 * What the server has said about signing in, so far. `plain`: only a password. `offered`: there is
 * a provider, and `first` is the one whose name stands for "the provider" in a sentence.
 */
export type Standing =
  | { state: "asking" }
  | { state: "failed" }
  | { state: "plain"; methods: SignInMethods }
  | { state: "offered"; methods: SignInMethods; first: SsoProvider };

/**
 * What the server last said counts, also when asking again has failed since: a button that was
 * there, and what somebody typed below it, do not go because a later request did.
 */
export function standingOf(data: SignInMethods | undefined, isError: boolean): Standing {
  if (data === undefined) return { state: isError ? "failed" : "asking" };
  const [first] = data.providers;
  return first === undefined
    ? { state: "plain", methods: data }
    : { state: "offered", methods: data, first };
}

/** What "the provider" is called in a sentence, also while the server has not said its name. */
export function providerNameOf(standing: Standing): ProviderName {
  return standing.state === "offered" ? standing.first.name : "the sign-in provider";
}

/** The standing for the screen that is drawn, and whether the server has been slow to answer. */
export function useStanding() {
  const methods = useSignInMethods();
  const standing = standingOf(methods.data, methods.isError);
  return {
    standing,
    /** The server has taken long enough that a form shows without its answer. */
    slow: useSlow(standing.state === "asking"),
    askAgain: () => void methods.refetch(),
  };
}

/** What the server offers, once it has said. */
export function methodsOf(standing: Standing): SignInMethods | null {
  switch (standing.state) {
    case "asking":
    case "failed":
      return null;
    case "plain":
    case "offered":
      return standing.methods;
  }
}
