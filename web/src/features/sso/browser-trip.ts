import { useState } from "react";

import type { AppSignInPurpose, ProviderName, StartSso } from "@/api/types";
import { desktopApp } from "@/lib/desktop";

import { goOnInBrowser, type InBrowser } from "./leave";

/**
 * What the desktop app takes to the browser of the system, where passkeys and password managers
 * work. An invite and a password that connects an account stay in the window of the app: what they
 * bring along must not be in an address.
 */
const purposes = {
  sign_in: "sign_in",
  again: "again",
  link: "link",
  invite: null,
  password_link: null,
  app: null,
} as const satisfies Record<StartSso["purpose"], AppSignInPurpose | null>;

/**
 * Whether the server is asked first. It says then whether the person has proven a moment ago who
 * they are, which connecting an account needs: nobody is sent off for something that ends in a no.
 */
const askedFirst = {
  sign_in: false,
  again: false,
  link: true,
} as const satisfies Record<AppSignInPurpose, boolean>;

/** Where the window of the app is to be afterwards. */
const nextOf = (sent: StartSso) => ("return_to" in sent ? sent.return_to : "/account/security");

interface Departing {
  purpose: StartSso;
  inWindow?: true;
}

/** `waiting`: the person is somewhere else. `stopped`: they said that they are not, any more. */
export type BrowserTrip =
  | { state: "none" }
  | { state: "waiting"; name: ProviderName; openAgain: () => void; stop: () => void }
  | { state: "stopped" };

type Trip = { state: "none" | "stopped" } | { state: "waiting"; name: ProviderName; to: InBrowser };

/** The part of a trip to a provider that is in the browser of the system. */
export function useBrowserTrip() {
  const [trip, setTrip] = useState<Trip>({ state: "none" });
  const purposeOf = ({ purpose: { purpose }, inWindow }: Departing) =>
    desktopApp() === null || inWindow === true ? null : purposes[purpose];

  const shown: BrowserTrip =
    trip.state === "waiting"
      ? {
          state: "waiting",
          name: trip.name,
          openAgain: () => goOnInBrowser(trip.to),
          // The app is told when the screen that waits is gone (`GoOnInBrowser`).
          stop: () => setTrip({ state: "stopped" }),
        }
      : { state: trip.state };
  return {
    trip: shown,
    /** Something new begins: that an earlier one was stopped is no news any more. */
    forget: () => setTrip({ state: "none" }),
    /** Whether this trip goes on in the browser, once the server has been asked. */
    takes: (departing: Departing): boolean => purposeOf(departing) !== null,
    /** The same, for one that the server need not be asked about. */
    takesAtOnce: (departing: Departing): boolean => {
      const purpose = purposeOf(departing);
      return purpose !== null && !askedFirst[purpose];
    },
    go: (
      { provider, name }: Pick<InBrowser, "provider"> & { name: ProviderName },
      sent: StartSso,
    ) => {
      const purpose = purposes[sent.purpose];
      if (purpose === null) return;
      const to = { provider, purpose, next: nextOf(sent) };
      setTrip({ state: "waiting", name, to });
      goOnInBrowser(to);
    },
  };
}
