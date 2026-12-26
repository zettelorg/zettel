import type { Unseen } from "./unseen";

/** Steps the author's browser has to put its text back itself. */
const PATIENCE = 40;

interface Note {
  text: Unseen;
  patience: number;
  /** The entry of the log whose author deleted the text. */
  since: number;
  /** The entry that brought it back. */
  settled: number | null;
}

/** Text the server left to the browser of its author, which puts it back in a better way. */
export class Notes {
  private notes: Note[] = [];

  add(text: Unseen, since: number): void {
    this.notes.push({ text, patience: PATIENCE, since, settled: null });
  }

  /** An update of that client added these characters, in the entry `at`. */
  settle(client: number, added: string, at: number): void {
    for (const note of this.notes) {
      const isBack = note.text.client === client && added.includes(note.text.text);
      if (note.settled === null && isBack) note.settled = at;
    }
  }

  /** Those the server has to put back itself, in the entry `at`. */
  takeOver(at: number, when: (client: number, patience: number) => boolean): Unseen[] {
    const due = this.notes.filter(
      ({ text, patience, settled }) => settled === null && when(text.client, patience),
    );
    for (const note of due) note.settled = at;
    return due.map(({ text }) => text);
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
        settled: note.settled !== null && note.settled <= stored ? note.settled : null,
      }));
  }
}
