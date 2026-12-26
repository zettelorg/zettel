/**
 * Small values kept in this browser. Everything under this prefix belongs to the person who is
 * signed in and is erased when they sign out; the theme, which belongs to the browser, is not.
 */
const prefix = "zettel:";

/** Storage can be blocked, which makes even naming it throw. The app then works without it. */
function attempt<T>(access: () => T, otherwise: T): T {
  try {
    return access();
  } catch {
    return otherwise;
  }
}

export function readStored(name: string): string | null {
  return attempt(() => window.localStorage.getItem(prefix + name), null);
}

/** Keeps `value` until sign-out. `null` forgets it. */
export function writeStored(name: string, value: string | null): void {
  attempt(() => {
    if (value === null) window.localStorage.removeItem(prefix + name);
    else window.localStorage.setItem(prefix + name, value);
  }, undefined);
}

/** Forgets everything under the prefix, in `sessionStorage` too. */
export function eraseStored(): void {
  for (const area of ["localStorage", "sessionStorage"] as const) {
    attempt(() => {
      const names = Object.keys(window[area]).filter((name) => name.startsWith(prefix));
      for (const name of names) window[area].removeItem(name);
    }, undefined);
  }
}
