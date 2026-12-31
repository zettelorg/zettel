/**
 * A lock that a page holds tells every other page of this browser something without the page's help:
 * the browser gives it back when the page goes, however it goes, so nothing is left of one that died
 * or that a phone has ended.
 *
 * A page that came over plain HTTP from another computer has no locks. Whoever uses one says the same
 * with a note in storage there, and says what becomes of the note of a page that died.
 */

/** The locks of this browser, or `null` where a page has none. */
export const locks = (): Pick<LockManager, "request" | "query"> | null =>
  "locks" in navigator ? navigator.locks : null;

/** What came of asking for a lock: `taken` if somebody has it, `none` if the browser gives none. */
type Given = "held" | "taken" | "none";

export interface PageLock {
  given: Promise<Given>;
  /** Gives it back, also before it was given. */
  release: () => void;
}

/** Asks for the lock of this name. If somebody has it, the page waits for it, or leaves it to them. */
export function holdLock(name: string, ifTaken: "wait" | "leave"): PageLock {
  let release: () => void = () => undefined;
  const held = new Promise<void>((resolve) => {
    release = resolve;
  });
  const given = new Promise<Given>((resolve) => {
    const asked = locks()?.request(name, { ifAvailable: ifTaken === "leave" }, (lock) => {
      resolve(lock === null ? "taken" : "held");
      // Held until this promise settles.
      return lock === null ? undefined : held;
    });
    if (asked === undefined) resolve("none");
    else asked.catch(() => resolve("none"));
  });
  return { given, release };
}
