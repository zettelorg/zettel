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

/** `localStorage` is shared by all tabs and lasts; `sessionStorage` is this tab's and ends with it. */
export type Area = "localStorage" | "sessionStorage";

export function readStored(name: string, area: Area = "localStorage"): string | null {
  return attempt(() => window[area].getItem(prefix + name), null);
}

/** Keeps `value` until sign-out. `null` forgets it. */
export function writeStored(name: string, value: string | null, area: Area = "localStorage") {
  attempt(() => {
    if (value === null) window[area].removeItem(prefix + name);
    else window[area].setItem(prefix + name, value);
  }, undefined);
}

/** The name under which it is kept whose data is on this browser's disk. */
export const PERSON = "person";

/** The account whose data is on this browser's disk, or `null` while it is nobody's. */
export const storedPerson = (): string | null => readStored(PERSON);

/** The names of the values that are kept, of those that begin so. */
export const storedNames = (start: string, area: Area = "localStorage"): string[] =>
  attempt(
    () =>
      Object.keys(window[area])
        .filter((name) => name.startsWith(prefix + start))
        .map((name) => name.slice(prefix.length)),
    [],
  );

/**
 * Forgets everything under the prefix, in `sessionStorage` too. The value named `kept` is never
 * touched, not even for a moment: another tab may be writing or reading it.
 */
export function eraseStored(kept?: string): void {
  for (const area of ["localStorage", "sessionStorage"] as const) {
    attempt(() => {
      const names = Object.keys(window[area]).filter((name) => name.startsWith(prefix));
      for (const name of names) {
        if (kept === undefined || name !== prefix + kept) window[area].removeItem(name);
      }
    }, undefined);
  }
}
