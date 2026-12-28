import { useSyncExternalStore } from "react";

import { readStored, writeStored } from "./storage";

const name = "sso-connecting";
const listeners = new Set<() => void>();

function set(value: "yes" | null): void {
  writeStored(name, value, "sessionStorage");
  for (const notify of listeners) notify();
}

/**
 * Notes for this tab alone that its person has proven with a password which account is theirs, and
 * left for the provider to connect it. If that does not work out, whatever the reason, the sign-in
 * page must not offer the provider as a way in: it would make a second account for them there. It
 * ends when somebody signs in, or says that they do not want to connect anything.
 */
export const rememberConnecting = (): void => set("yes");

export const clearConnecting = (): void => set(null);

/** Read by a page that Back brings out of the browser's memory as well, and so told of each change. */
export function useConnecting(): boolean {
  return useSyncExternalStore(
    (notify) => {
      listeners.add(notify);
      return () => {
        listeners.delete(notify);
      };
    },
    () => readStored(name, "sessionStorage") !== null,
  );
}
