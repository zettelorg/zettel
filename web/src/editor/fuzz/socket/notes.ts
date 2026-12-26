import type { ClockRange } from "../../collab/rescue";
import type { Typed, Unseen } from "./unseen";

/** Updates the page of the author has to put the text back itself. */
const PATIENCE = 40;

/** One unit of the text, and the entry of the log with which it was dealt with. */
interface Waiting extends Typed {
  done: number | null;
}

interface Note {
  /** What to write if the page does not. */
  unseen: Unseen;
  waiting: Waiting[];
  patience: number;
  /** The entry of the log whose author deleted the text. */
  since: number;
}

/** What decides whether the server has waited long enough. */
export interface Due {
  client: number;
  patience: number;
  units: readonly Typed[];
}

const isOpen = ({ waiting }: Note): boolean => waiting.some(({ done }) => done === null);

/** The characters of a text in what was added, and how many others are in between. */
interface Found {
  run: Typed[];
  passed: number;
}

/**
 * Where the wanted characters stand next to each other in `added`. In between there may only be some
 * that are `taken`, for something else that was put back with them, and `most` others.
 */
function findRun(
  added: readonly Typed[],
  wanted: readonly Typed[],
  taken: ReadonlySet<Typed>,
  most: number,
): Found | null {
  let best: Found | null = null;
  for (const start of added.keys()) {
    if (added[start]?.unit !== wanted[0]?.unit) continue;
    const found = follow(added.slice(start), wanted, taken, best ? best.passed - 1 : most);
    if (found) best = found;
  }
  return best;
}

function follow(
  added: readonly Typed[],
  wanted: readonly Typed[],
  taken: ReadonlySet<Typed>,
  most: number,
): Found | null {
  const found: Found = { run: [], passed: 0 };
  for (const one of added) {
    if (found.run.length === wanted.length || found.passed > most) break;
    if (taken.has(one)) continue;
    if (one.unit === wanted[found.run.length]?.unit) found.run.push(one);
    else found.passed += 1;
  }
  return found.run.length === wanted.length && found.passed <= most ? found : null;
}

/** Text the server left to the page of its author, which puts it back in a better way. */
export class Notes {
  private notes: Note[] = [];

  add(unseen: Unseen, since: number): void {
    const waiting = unseen.units.map((unit) => ({ ...unit, done: null }));
    this.notes.push({ unseen, waiting, patience: PATIENCE, since });
  }

  /**
   * The page says that it put back what it typed at these clocks, with the entry `at`, which `added`
   * something. Each range is decided for itself: its characters leave the notes of this client if they
   * are there under later clocks, next to each other or with only others of the claim in between, and as
   * many more as were named without a note of them. What was added once counts once.
   */
  settle(client: number, clocks: readonly ClockRange[], added: readonly Typed[], at: number): void {
    const open = this.notes
      .filter(({ unseen }) => unseen.client === client)
      .flatMap(({ waiting }) => waiting)
      .filter(({ done }) => done === null)
      .toSorted((a, b) => a.clock - b.clock);
    let ranges = clocks.map(([start, length]) => ({
      wanted: open.filter(({ clock }) => clock >= start && clock < start + length),
      later: added.filter(({ clock }) => clock >= start + length),
    }));
    const named = clocks.reduce((sum, [, length]) => sum + length, 0);
    let unknown = named - ranges.reduce((sum, { wanted }) => sum + wanted.length, 0);
    const taken = new Set<Typed>();
    const isFound = ({ wanted, later }: (typeof ranges)[number], most: number) => {
      const found = findRun(later, wanted, taken, most);
      if (!found) return false;
      unknown -= found.passed;
      for (const one of found.run) taken.add(one);
      for (const one of wanted) one.done = at;
      return true;
    };
    // One that is found can be what stands between the characters of another one.
    for (const isStrict of [true, false]) {
      for (let count = -1; count !== ranges.length;) {
        count = ranges.length;
        ranges = ranges.filter((range) => !isFound(range, isStrict ? 0 : unknown));
      }
    }
  }

  /**
   * Somebody who saw it deleted some of it, or moved it on, so that does not have to come back. The
   * page of its author hears of both changes at once and will not put it back either.
   */
  erase(isErased: (client: number, clock: number) => boolean, at: number): void {
    for (const { unseen, waiting } of this.notes) {
      for (const one of waiting) {
        if (one.done === null && isErased(unseen.client, one.clock)) one.done = at;
      }
    }
  }

  /** What the server has to put back itself, with the entry `at`. */
  takeOver(at: number, when: (note: Readonly<Due>) => boolean): Unseen[] {
    const due = this.notes.filter((note) => {
      const { unseen, patience, waiting } = note;
      return (
        isOpen(note) &&
        when({
          client: unseen.client,
          patience,
          units: waiting.filter(({ done }) => done === null),
        })
      );
    });
    return due.map(({ unseen, waiting }) => {
      const units = waiting.filter(({ done }) => done === null);
      for (const one of units) one.done = at;
      return { ...unseen, units };
    });
  }

  isEmpty(): boolean {
    return !this.notes.some(isOpen);
  }

  passTime(): void {
    for (const note of this.notes) note.patience -= 1;
  }

  /** Only what was stored outlives a crash. */
  crash(stored: number): void {
    this.notes = this.notes
      .filter(({ since }) => since <= stored)
      .map((note) => ({
        ...note,
        patience: PATIENCE,
        waiting: note.waiting.map((one) => ({
          ...one,
          done: one.done !== null && one.done <= stored ? one.done : null,
        })),
      }));
  }
}
