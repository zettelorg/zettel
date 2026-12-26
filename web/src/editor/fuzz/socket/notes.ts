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

/** Stands where text was taken out of another one. No page writes it. */
const GAP = "\0";

/**
 * What of `added` is the wanted text, up to where it ends. Its author can have typed in the middle of
 * it before they heard that it was gone, so something else may be in between.
 */
function findIn(added: readonly Typed[], wanted: readonly Typed[]): Typed[] {
  const found: Typed[] = [];
  for (const [at, one] of added.entries()) {
    const [next, second] = wanted.slice(found.length);
    // Many emoji have the same first half.
    const isHalf = /^[\ud800-\udbff]$/.test(one.unit);
    if (one.unit !== next?.unit || (isHalf && added[at + 1]?.unit !== second?.unit)) continue;
    found.push(one);
  }
  return found;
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
   * something. Every character that is named leaves its note, if all those of the note are there in
   * their order under later clocks. What was added once counts once.
   */
  settle(client: number, clocks: readonly ClockRange[], added: readonly Typed[], at: number): void {
    const isNamed = ({ clock }: Typed) =>
      clocks.some(([start, length]) => clock >= start && clock < start + length);
    for (const { unseen, waiting } of this.notes) {
      if (unseen.client !== client) continue;
      const named = waiting.filter((one) => one.done === null && isNamed(one));
      const last = Math.max(...named.map(({ clock }) => clock));
      const used = findIn(
        added.filter(({ clock }) => clock > last),
        named,
      );
      if (used.length < named.length) continue;
      for (const one of used) one.unit = GAP;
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
