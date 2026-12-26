/**
 * Which rows are on screen while somebody types. A key that finds nothing does not empty the
 * list: about one key in fifty finds nothing on the way to a word that does, and a list that
 * comes and goes under the eyes is worse than one that is a key behind. The last rows stay,
 * dimmed, and only when the typing has rested does the list say that nothing was found.
 *
 * It is a function of its events alone. The clock is one of them.
 */

/** How long after the last key the list says that nothing was found. */
export const REST_MS = 300;

export interface LastRows<Row> {
  rows: readonly Row[];
  /** The rows are those of an earlier text, and cannot be chosen. */
  dimmed: boolean;
  /** The typing has rested on a text that finds nothing. */
  nothing: boolean;
  /** When the last key was pressed. */
  typedAt: number;
  /** When to send a `tick`, or `null` when no time matters. */
  wakeAt: number | null;
}

export type RowsEvent<Row> =
  /** A key. */
  | { type: "typed"; at: number }
  /** The rows for what is typed now. Without text an empty list is an answer too. */
  | { type: "found"; rows: readonly Row[] }
  /** What is typed now finds nothing. */
  | { type: "none"; at: number }
  /** It finds nothing here, and somebody else is still looking: too early to say so. */
  | { type: "waiting" }
  | { type: "tick"; at: number }
  | { type: "closed" };

export function initialRows<Row>(): LastRows<Row> {
  return { rows: [], dimmed: false, nothing: false, typedAt: 0, wakeAt: null };
}

/** Dimmed rows, and the sentence once the typing has rested at `at`. */
function dimmedAt<Row>(state: LastRows<Row>, at: number): LastRows<Row> {
  const restsAt = state.typedAt + REST_MS;
  const nothing = at >= restsAt;
  return { ...state, dimmed: true, nothing, wakeAt: nothing ? null : restsAt };
}

export function lastRows<Row>(state: LastRows<Row>, event: RowsEvent<Row>): LastRows<Row> {
  switch (event.type) {
    case "typed":
      // After the sentence the old rows are gone for good: shown again for the moment until the
      // next answer, they would only flash.
      if (state.nothing) return { ...initialRows(), typedAt: event.at };
      // The rows stay as they are until there is an answer.
      return { ...state, typedAt: event.at, wakeAt: state.dimmed ? event.at + REST_MS : null };
    case "found":
      return { ...state, rows: event.rows, dimmed: false, nothing: false, wakeAt: null };
    case "none":
      return dimmedAt(state, event.at);
    case "waiting":
      // The last rows stay dimmed for as long as it takes. No clock ends the waiting.
      return { ...state, dimmed: true, nothing: false, wakeAt: null };
    case "tick":
      return state.dimmed && !state.nothing ? dimmedAt(state, event.at) : state;
    case "closed":
      return initialRows();
  }
}
