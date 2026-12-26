import { useEffect, useEffectEvent, useRef, useState } from "react";

import type { SignInMethods, SsoProvider } from "@/api/types";
import { readStored, writeStored } from "@/lib/storage";

import type { Place, SignInAddress } from "./address";

/** Everything that decides whether somebody is sent to the provider without being asked. */
export interface Arrival {
  place: Place;
  address: SignInAddress;
  /** Somebody signed out in this browser, in any tab, and nobody has signed in since. */
  signedOut: boolean;
  /** Somebody said "Stay here" in this tab, and nobody has signed in since. */
  stayed: boolean;
  /**
   * The password form came up before the server said what it offers, because it was slow or
   * failed at first. Somebody may be typing into it.
   */
  formCameFirst: boolean;
  methods: SignInMethods;
}

/**
 * The provider to go to without a click, or `null` to wait for the person. Going by itself is
 * right in one situation only: somebody opens the sign-in page with nothing else in its address,
 * on a server set up for it or through `with=…`.
 *
 * Never in the dialog: the page below it may hold text that is not saved. Never after a failure:
 * it would come straight back. Never after signing out, in any tab: the provider still knows the
 * person and would sign them in again, which undoes what they just did. Never after "Stay here"
 * in this tab: Back from the provider would otherwise leave for it again. Never with `password`,
 * the address that exists to get around all of this. And never when the password form came up
 * first, because the server was slow to say what it offers: the page would leave under a typist.
 */
export function automaticProvider(arrival: Arrival): SsoProvider | null {
  const { place, address, signedOut, stayed, formCameFirst, methods } = arrival;
  const waits = place === "dialog" || signedOut || stayed || address.signedOut || address.password;
  if (waits || formCameFirst || address.failure !== null) return null;
  const key = address.with ?? methods.redirect_to;
  return methods.providers.find((provider) => provider.key === key) ?? null;
}

const stay = "sso-stay";

/**
 * Notes for this tab that its person chose to stay on the sign-in page. Like every note of the
 * browser it is erased when somebody signs in.
 */
export function rememberStay(): void {
  writeStored(stay, "yes", "sessionStorage");
}

export function choseToStay(): boolean {
  return readStored(stay, "sessionStorage") !== null;
}

/** `going`: the provider this visit goes to by itself, or `null` when it waits for the person. */
type Decision = { made: false } | { made: true; going: SsoProvider | null };

const waiting: Decision = { made: true, going: null };

/**
 * Goes to the provider once, if this is the situation for it. It is decided once for a visit: when
 * the server has first said what it offers, which is when `arrival` is first there. What the
 * server says later, an address that changes, or a second drawing sends nobody away.
 *
 * `going` is set while the page is on its way by itself, for it to say where it is headed. It ends
 * when the attempt is `over` without the page having left, and when somebody says to `stay`:
 * from then on the page is an ordinary one, and a click on it is a click.
 */
export function useAutomaticStart(
  arrival: Arrival | null,
  start: (provider: SsoProvider) => void,
  over: boolean,
) {
  const [decision, setDecision] = useState<Decision>({ made: false });
  // In the drawing that first has the answer, so that no other screen shows in between.
  if (!decision.made && arrival !== null) {
    setDecision({ made: true, going: automaticProvider(arrival) });
  }
  const going = decision.made ? decision.going : null;
  if (going !== null && over) setDecision(waiting);

  const started = useRef(false);
  const begin = useEffectEvent(start);
  useEffect(() => {
    if (going === null || started.current) return;
    started.current = true;
    begin(going);
  }, [going]);

  return {
    going: over ? null : going,
    stay: () => {
      rememberStay();
      setDecision(waiting);
    },
  };
}
