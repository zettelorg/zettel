import type { Client } from "./client";
import { type Counts, countCharacters, missing } from "./entries";

/** The letters that lines with the same text are made of. Nobody types them. */
export const EQUAL_LINES = ["ΑΒ", "ΑΒΓ", "Δ"] as const;

export const isEqualLetter = (char: string): boolean =>
  EQUAL_LINES.some((line) => line.includes(char));

/**
 * Counts the letters of lines that say the same, of which none can be told from another one. There
 * have to be as many as at first, without those that somebody deleted on purpose.
 */
export class Tally {
  private readonly wanted = new Map<string, number>();

  get isEmpty(): boolean {
    return this.wanted.size === 0;
  }

  begin(text: string): void {
    for (const char of text) {
      if (isEqualLetter(char)) this.wanted.set(char, (this.wanted.get(char) ?? 0) + 1);
    }
  }

  /** Somebody has changed the page, and was allowed to remove letters. */
  observe(before: Counts, after: Counts, isAllowed: (char: string) => boolean): void {
    for (const [char, count] of missing(before, after)) {
      const wanted = this.wanted.get(char);
      if (wanted !== undefined && isAllowed(char)) this.wanted.set(char, wanted - count);
    }
  }

  /** The letters of which there are too few. */
  lost({ editor }: Client): string[] {
    return [...missing(this.wanted, countCharacters(editor.state.doc)).keys()];
  }
}
