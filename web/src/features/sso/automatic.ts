import { useEffect, useEffectEvent, useRef, useState } from "react";

import type { SignInMethods, SsoProvider } from "@/api/types";

import type { Place, SignInAddress } from "./address";

/** Everything that decides whether somebody is sent to the provider without being asked. */
export interface Arrival {
  place: Place;
  address: SignInAddress;
  /** Somebody signed out in this browser, in any tab, and nobody has signed in since. */
  signedOut: boolean;
  methods: SignInMethods;
}

/**
 * The provider to go to without a click, or `null` to wait for the person. Going by itself is
 * right in one situation only: somebody opens the sign-in page with nothing else in its address,
 * on a server set up for it or through `with=…`.
 *
 * Never in the dialog: the page below it may hold text that is not saved. Never after a failure:
 * it would come straight back. Never after signing out, in any tab: the provider still knows the
 * person and would sign them in again, which undoes what they just did. And never with
 * `password`, the address that exists to get around all of this.
 */
export function automaticProvider({
  place,
  address,
  signedOut,
  methods,
}: Arrival): SsoProvider | null {
  const waits = place === "dialog" || signedOut || address.signedOut || address.password;
  if (waits || address.failure !== null) return null;
  const key = address.with ?? methods.redirect_to;
  return methods.providers.find((provider) => provider.key === key) ?? null;
}

/**
 * Goes to the provider once, if this is the situation for it. It is decided when the page is first
 * drawn and never again: an address that changes later, or a second drawing, sends nobody away.
 * `going` stays set until `wait` is called, for the page to say where it is headed.
 */
export function useAutomaticStart(arrival: Arrival, start: (provider: SsoProvider) => void) {
  const [going, setGoing] = useState(() => automaticProvider(arrival));
  const started = useRef(false);
  const begin = useEffectEvent(start);
  useEffect(() => {
    if (going === null || started.current) return;
    started.current = true;
    begin(going);
  }, [going]);
  return { going, wait: () => setGoing(null) };
}
