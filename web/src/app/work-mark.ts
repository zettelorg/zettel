import { holdLock, locks, type PageLock } from "@/lib/page-lock";
import { eraseStored, readStored, writeStored } from "@/lib/storage";

/**
 * How a tab says that it has unsaved work in a way that others can read without its help: a tab that
 * the browser has put to sleep, or one that is busy, answers no question, and must not be taken for
 * a tab with nothing.
 *
 * Where the browser has them, the mark is a lock that the tab holds while it has work
 * (`lib/page-lock.ts`). Elsewhere it is a note beside the person's other small values. A tab
 * takes its note away when its page goes, and puts it back if the page comes back as it was. One
 * that dies leaves its note behind, and the next one that asks is told of work that does not
 * answer, until somebody signs out, which erases the notes.
 */

const LOCK = "zettel-unsaved:";
const NOTES = "unsaved-tabs";

const noted = (): string[] => (readStored(NOTES) ?? "").split(" ").filter(Boolean);

function note(tab: string, has: boolean): void {
  // Every write is told to all other tabs. One that changes nothing is left out.
  if (noted().includes(tab) === has) return;
  const others = noted().filter((one) => one !== tab);
  const all = has ? [...others, tab] : others;
  writeStored(NOTES, all.length === 0 ? null : all.join(" "));
}

/** The lock of this tab, or `null` while it has no work. */
let mark: PageLock | null = null;

function lock(tab: string, has: boolean): void {
  if (has) {
    // Nobody else asks for this name. The one before may be on its way back still.
    mark ??= holdLock(LOCK + tab, "wait");
    return;
  }
  mark?.release();
  mark = null;
}

/** Says for everybody to read whether this tab has unsaved work. */
export function markWork(tab: string, has: boolean): void {
  if (locks()) lock(tab, has);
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
