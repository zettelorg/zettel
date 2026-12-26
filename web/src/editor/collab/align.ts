/** Two sequences next to each other: for each element of the first, which of the second it is. */
export type Alignment = (number | null)[];

/** A space is everywhere, so finding one says little. */
const worth = (char: string): number => (/^\s$/.test(char) ? 0.25 : 1);

/** Of equally good alignments the one that moves the text least. Never outweighs a character. */
const costOfMoving = (distance: number): number => Math.min(Math.abs(distance), 1000) / 1e6;

/**
 * The alignment of `wanted` with `present` that keeps the order and has the most in common. What is
 * together in both counts twice, so that words are found and not letters here and there. `start` is
 * where `wanted` began.
 */
export function align(
  wanted: readonly string[],
  present: readonly string[],
  start: number,
): Alignment {
  const width = present.length + 1;
  // The best up to here, and the best that ends in a match here.
  const best = new Float64Array((wanted.length + 1) * width);
  const matched = new Float64Array(best.length).fill(-1);
  const at = (row: number, column: number) => row * width + column;
  const read = (table: Float64Array, row: number, column: number) => table[at(row, column)] ?? 0;
  for (const [row, char] of wanted.entries()) {
    for (const [column, other] of present.entries()) {
      if (char === other) {
        const together = read(matched, row, column) + worth(char);
        const gain = worth(char) - costOfMoving(column - row - start);
        matched[at(row + 1, column + 1)] = gain + Math.max(read(best, row, column), together);
      }
      best[at(row + 1, column + 1)] = Math.max(
        read(matched, row + 1, column + 1),
        read(best, row, column + 1),
        read(best, row + 1, column),
      );
    }
  }
  return trace(wanted, present, (row, column) => ({
    isMatch: read(matched, row, column) === read(best, row, column),
    isAbove: read(best, row - 1, column) === read(best, row, column),
    // The match before belongs to it when that made it worth more.
    isTogether:
      read(matched, row - 1, column - 1) + worth(wanted[row - 1] ?? "") >
      read(best, row - 1, column - 1),
  }));
}

interface Cell {
  isMatch: boolean;
  isAbove: boolean;
  isTogether: boolean;
}

/** Goes back from the end and reads which elements were matched. */
function trace(
  wanted: readonly string[],
  present: readonly string[],
  cellAt: (row: number, column: number) => Cell,
): Alignment {
  const alignment: Alignment = wanted.map(() => null);
  let [row, column] = [wanted.length, present.length];
  let hasToMatch = false;
  while (row > 0 && column > 0) {
    const { isMatch, isAbove, isTogether } = cellAt(row, column);
    if (hasToMatch || isMatch) {
      alignment[row - 1] = column - 1;
      hasToMatch = isTogether;
      row -= 1;
      column -= 1;
    } else if (isAbove) row -= 1;
    else column -= 1;
  }
  return alignment;
}
