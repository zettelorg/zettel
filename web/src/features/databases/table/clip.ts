/**
 * Cells as a spreadsheet writes them to the clipboard and reads them: a tab between two cells, a line for each row, and
 * quotes around a cell with one of these in it.
 */

const quoted = (cell: string): string =>
  /[\t\n\r"]/.test(cell) ? `"${cell.replaceAll('"', '""')}"` : cell;

export const toTable = (rows: readonly (readonly string[])[]): string =>
  rows.map((cells) => cells.map(quoted).join("\t")).join("\n");

/** Reads the quoted cell that begins at `from`. Gives what it says and where it ends. */
function quotedAt(text: string, from: number): { cell: string; end: number } | null {
  let cell = "";
  let at = from + 1;
  for (;;) {
    const quote = text.indexOf('"', at);
    if (quote < 0) return null;
    cell += text.slice(at, quote);
    if (text[quote + 1] !== '"') return { cell, end: quote + 1 };
    cell += '"';
    at = quote + 2;
  }
}

const isEnd = (sign: string | undefined) => sign === undefined || sign === "\t" || sign === "\n";

/** What was pasted, as rows of cells. A text without a tab and without a line break is one cell. */
export function fromTable(pasted: string): string[][] {
  // The last line of what a spreadsheet writes ends as every other one does, and is no empty row.
  const text = pasted.replace(/\r\n?/g, "\n").replace(/\n$/, "");
  const rows: string[][] = [[]];
  let at = 0;
  for (;;) {
    const quote = text[at] === '"' ? quotedAt(text, at) : null;
    // A quote in the middle of a cell, or one that never ends, is a letter as any other.
    const isQuoted = quote !== null && isEnd(text[quote.end]);
    const end = isQuoted ? quote.end : at + text.slice(at).search(/[\t\n]|$/);
    rows.at(-1)?.push(isQuoted ? quote.cell : text.slice(at, end));
    if (text[end] === undefined) return rows;
    if (text[end] === "\n") rows.push([]);
    at = end + 1;
  }
}

/** Where the cells of a paste go. */
export interface Pasting<Line, Column> {
  /** The rows from the marked cell on, and whether there can be more after them. */
  lines: readonly Line[];
  columns: readonly Column[];
  /** How many of both are marked: one thing that is pasted over several goes into each of them. */
  marked: { lines: number; columns: number };
}

export interface Pasted<Line, Column> {
  cells: { line: Line; column: Column; text: string }[];
  /** What goes into rows that are not there yet, each as its cells from the first column of the paste on. */
  more: { column: Column; text: string }[][];
}

/** Lays what was pasted over the cells. What goes beyond the last column is left out, as a spreadsheet does. */
export function layOut<Line, Column>(
  rows: readonly (readonly string[])[],
  { lines, columns, marked }: Pasting<Line, Column>,
): Pasted<Line, Column> {
  const [first = []] = rows;
  const isOne = rows.length === 1 && first.length === 1;
  // Below the last row nothing is marked, and one thing makes one row there.
  const count = lines.length === 0 ? 1 : marked.lines;
  const filled = isOne
    ? Array.from({ length: count }, () =>
        Array.from({ length: marked.columns }, () => first[0] ?? ""),
      )
    : rows;
  const laid = filled.map((cells) =>
    cells.flatMap((text, at) => {
      const column = columns[at];
      return column === undefined ? [] : [{ column, text }];
    }),
  );
  return {
    cells: laid.flatMap((cells, at) => {
      const line = lines[at];
      return line === undefined ? [] : cells.map((cell) => ({ line, ...cell }));
    }),
    more: laid.slice(lines.length),
  };
}
