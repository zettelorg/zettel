import type { ReactNode } from "react";

import type { SwitcherView } from "./view";

export interface NotesProps {
  view: Pick<SwitcherView, "lines" | "chips" | "canDropFilters">;
  /** Takes one filter away, by its key, or all of them. */
  onDropFilter: (key: string | null) => void;
}

const drop =
  "mt-1 rounded-xs font-medium text-accent-text underline-offset-[3px] hover:underline focus-visible:outline-2 focus-visible:outline-accent-text";

/** Whether the lines and the ways out stand above the list: what comes below them moves no button. */
export const notesFirst = ({ canDropFilters }: Pick<SwitcherView, "canDropFilters">) =>
  canDropFilters;

/**
 * The lines under the list, as `sentences.ts` wrote them, and the ways out when filters hide
 * everything: each of them by its name, and all at once. `null` when there is nothing to say.
 */
export function notesFor({ view, onDropFilter }: NotesProps): ReactNode {
  if (view.lines.length === 0) return null;
  const { chips, canDropFilters } = view;
  // One alone is all of them.
  const named = chips.length > 1 ? chips : [];
  const [first, ...rest] = view.lines;
  return (
    <>
      <p>{first}</p>
      {canDropFilters && (
        <div className="flex flex-wrap gap-x-3">
          {named.map(({ key, label }) => (
            <button key={key} type="button" className={drop} onClick={() => onDropFilter(key)}>
              Without “{label}”
            </button>
          ))}
          <button type="button" className={drop} onClick={() => onDropFilter(null)}>
            Search without filters
          </button>
        </div>
      )}
      {rest.map((line) => (
        <p key={line}>{line}</p>
      ))}
    </>
  );
}
