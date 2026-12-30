import type { AppSignInPurpose, ProviderKey, ReturnPath } from "@/api/types";

import type { AppAddress } from "./app-address";
import type { ProviderAddress } from "./provider-address";

/**
 * How the page is left. After `assign`, Back returns to it, which is right for a button somebody
 * pressed. After `replace` it does not, which is right for a page that left by itself and would
 * leave again.
 */
export type Leaving = "assign" | "replace";

/**
 * Sends the browser to a provider. This file is the one place that sends it to another site, and only to an
 * address that was checked: `ProviderAddress.read`, `AppAddress.read`.
 */
export function leaveForProvider(to: ProviderAddress, how: Leaving): void {
  window.location[how](to.href);
}

/** Calls off a navigation that has begun, while the other site has not answered yet. */
export function stopLeaving(): void {
  window.stop();
}

/** Sends the browser to the desktop app that waits on its computer. */
export function leaveForApp(to: AppAddress): void {
  window.location.replace(to.href);
}

/** A sign-in that the desktop app is to begin in the browser of the system. */
export interface InBrowser {
  provider: ProviderKey;
  purpose: AppSignInPurpose;
  /** Where the window of the app goes afterwards. */
  next: ReturnPath;
}

/** What the desktop app knows by its address (`desktop/src/main/sign-in/request.ts`). */
const START = "/app-sign-in";
const STOP = "/app-sign-in/stop";

/**
 * Asks the desktop app around this page to go on in the browser of the system, or to open it once
 * more. The app sees where the page is about to go, stops it, and opens the browser if a person
 * has pressed something. So this page stays as it is. In an app that does not know this yet, the
 * page at that address signs in in the window, as before (`app-page.tsx`).
 */
export function goOnInBrowser({ provider, purpose, next }: InBrowser): void {
  const search = new URLSearchParams({ provider, purpose, next });
  window.location.assign(`${START}?${search.toString()}`);
}

/**
 * Tells the desktop app that nobody waits for the browser any more. Only an app that knows this
 * address is ever told, and it opens no window for it.
 *
 * It is asked for as a new window, because a page that is about to go there is asked first whether
 * it holds something unsaved. The app would hear nothing from whoever then says "Stay", and would
 * wait on. And a page that the app is loading just now is not called off by this.
 */
export function stopInBrowser(): void {
  window.open(STOP);
}
