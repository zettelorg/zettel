import type { ProviderAddress } from "./provider-address";

/**
 * How the page is left. After `assign`, Back returns to it, which is right for a button somebody
 * pressed. After `replace` it does not, which is right for a page that left by itself and would
 * leave again.
 */
export type Leaving = "assign" | "replace";

/**
 * The one place in the app that sends the browser to another site. It takes only an address that
 * `ProviderAddress.read` has checked.
 */
export function leaveForProvider(to: ProviderAddress, how: Leaving): void {
  window.location[how](to.href);
}

/** Calls off a navigation that has begun, while the other site has not answered yet. */
export function stopLeaving(): void {
  window.stop();
}
