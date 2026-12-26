import type { Client } from "./client";
import { type Counts, countCharacters, missing } from "./entries";

/** The letters that lines with the same text are made of. */
export const EQUAL_LINES = ["ΑΒ", "ΑΒΓ", "Δ"] as const;

export const isEqualLetter = (char: string): boolean =>
  EQUAL_LINES.some((line) => line.includes(char));

/** A text that nobody can tell from another one. */
export const isEqualText = (text: string): boolean =>
  text !== "" && Array.from(text).every(isEqualLetter);

/**
 * Counts the letters of lines that say the same, of which none can be told from another one. There
 * have to be as many as at first, without those that somebody deleted on purpose.
 */
export class Tally {
  private readonly wanted = new Map<string, number>();
  /** Who has typed them, by the letter and the line. */
  private readonly typists = new Map<string, Set<number>>();

  get isEmpty(): boolean {
    return this.wanted.size === 0;
  }

  begin(text: string): void {
    for (const char of text) {
      if (isEqualLetter(char)) this.wanted.set(char, (this.wanted.get(char) ?? 0) + 1);
    }
  }

  /** Somebody has typed a text that is there already, into the line of that name. */
  typed(before: Counts, after: Counts, person: number, line: string): void {
    for (const [char, count] of missing(after, before)) {
      if (!isEqualLetter(char)) continue;
      this.wanted.set(char, (this.wanted.get(char) ?? 0) + count);
      const place = `${char} ${line}`;
      this.typists.set(place, (this.typists.get(place) ?? new Set()).add(person));
    }
  }

  /** Somebody has changed the page, and was allowed to remove letters. */
  observe(before: Counts, after: Counts, isAllowed: (char: string) => boolean): void {
    for (const [char, count] of missing(before, after)) {
      const wanted = this.wanted.get(char);
      if (wanted !== undefined && isAllowed(char)) this.wanted.set(char, wanted - count);
    }
  }

  /**
   * The letters of which there are too few, each with a cause. Two people can type the same into a line
   * that both write again. One of these lines stays if the page does not know where it comes from.
   */
  lost({ editor }: Client): Map<string, string> {
    const gone = [...missing(this.wanted, countCharacters(editor.state.doc)).keys()];
    const isShared = (char: string) =>
      [...this.typists].some(([place, { size }]) => place.startsWith(char) && size > 1);
    return new Map(
      gone.map((char) => [
        char,
        isShared(char) ? "two people typed the same into one line" : "one of equal lines",
      ]),
    );
  }
}
