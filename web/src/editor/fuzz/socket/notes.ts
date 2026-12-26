import type { ClockRange } from "../../collab/rescue";
import type { Unseen } from "./unseen";

/** Updates the page of the author has to put the text back itself. */
const PATIENCE = 40;

/** One unit of the text, and the entry of the log with which it was dealt with. */
interface Waiting {
  clock: number;
  unit: string;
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
  since: number;
}

const isOpen = ({ waiting }: Note): boolean => waiting.some(({ done }) => done === null);

/** Whether all of it is there. In any order: a page puts several parts back from the end. */
function holds(text: string, wanted: readonly string[]): boolean {
  const left = text.split("");
  return wanted.every((unit) => {
    const at = left.indexOf(unit);
    if (at !== -1) left.splice(at, 1);
    return at !== -1;
  });
}

/** Text the server left to the page of its author, which puts it back in a better way. */
export class Notes {
  private notes: Note[] = [];

  add(unseen: Unseen, since: number): void {
    const waiting = unseen.units.map((unit) => ({ ...unit, done: null }));
    this.notes.push({ unseen, waiting, patience: PATIENCE, since });
  }

  /**
   * The page says that it put back what it typed at these clocks, with the entry `at`, which added
   * `text`. Nobody can take back more than there is.
   */
  settle(client: number, clocks: readonly ClockRange[], text: string, at: number): void {
    const isNamed = (clock: number) =>
      clocks.some(([start, length]) => clock >= start && clock < start + length);
    for (const { unseen, waiting } of this.notes) {
      if (unseen.client !== client) continue;
      const named = waiting.filter(({ clock, done }) => done === null && isNamed(clock));
      if (
        !holds(
          text,
          named.map(({ unit }) => unit),
        )
      )
        continue;
      for (const one of named) one.done = at;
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
      const { unseen, patience, since } = note;
      return isOpen(note) && when({ client: unseen.client, patience, since });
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
