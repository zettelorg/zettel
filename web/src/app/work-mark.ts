import { eraseStored, readStored, writeStored } from "@/lib/storage";

/**
 * How a tab says that it has unsaved work in a way that others can read without its help: a tab that
 * the browser has put to sleep, or one that is busy, answers no question, and must not be taken for
 * a tab with nothing.
 *
 * Where the browser has them, the mark is a lock that the tab holds while it has work. The browser
 * gives it back when the tab goes, however it goes. A page that came over plain HTTP from another
 * computer has no locks: there the mark is a note beside the person's other small values. A tab
 * takes its note away when its page goes, and puts it back if the page comes back as it was. One
 * that dies leaves its note behind, and the next one that asks is told of work that does not
 * answer, until somebody signs out, which erases the notes.
 */

const LOCK = "zettel-unsaved:";
const NOTES = "unsaved-tabs";

type Locks = Pick<LockManager, "request" | "query">;

const locks = (): Locks | null => ("locks" in navigator ? navigator.locks : null);

const noted = (): string[] => (readStored(NOTES) ?? "").split(" ").filter(Boolean);

function note(tab: string, has: boolean): void {
  // Every write is told to all other tabs. One that changes nothing is left out.
  if (noted().includes(tab) === has) return;
  const others = noted().filter((one) => one !== tab);
  const all = has ? [...others, tab] : others;
  writeStored(NOTES, all.length === 0 ? null : all.join(" "));
}

/** Gives the lock back, or `null` while this tab holds none. */
let release: (() => void) | null = null;

function lock(manager: Locks, tab: string, has: boolean): void {
  if (!has) {
    release?.();
    release = null;
    return;
  }
  if (release !== null) return;
  const held = new Promise<void>((resolve) => {
    release = resolve;
  });
  // Held until the promise settles. Nobody else asks for this name, so it is given at once.
  void manager.request(LOCK + tab, () => held).catch(() => undefined);
}

/** Says for everybody to read whether this tab has unsaved work. */
export function markWork(tab: string, has: boolean): void {
  const manager = locks();
  if (manager) lock(manager, tab, has);
  else note(tab, has);
}

/** The other tabs that say they have unsaved work, whether or not they would answer. */
export async function tabsWithWork(me: string): Promise<Set<string>> {
  const manager = locks();
  if (!manager) return new Set(noted().filter((tab) => tab !== me));
  const { held = [] } = await manager.query();
  const names = held.flatMap(({ name }) =>
    name?.startsWith(LOCK) ? [name.slice(LOCK.length)] : [],
  );
  return new Set(names.filter((tab) => tab !== me));
}

/** Forgets every note, for a test. Signing out does the same by erasing what is stored. */
export const forgetMarks = eraseStored;
