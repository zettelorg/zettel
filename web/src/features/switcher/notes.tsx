import type { ReactNode } from "react";

import type { SwitcherView } from "./view";

export interface NotesProps {
  view: Pick<SwitcherView, "lines" | "canDropFilters">;
  onDropFilters: () => void;
}

/**
 * The lines under the list, as `sentences.ts` wrote them, and the way out when filters hide
 * everything. `null` when there is nothing to say.
 */
export function notesFor({ view, onDropFilters }: NotesProps): ReactNode {
  if (view.lines.length === 0) return null;
  return (
    <>
      {view.lines.map((line) => (
        <p key={line}>{line}</p>
      ))}
      {view.canDropFilters && (
        <button
          type="button"
          className="mt-1 rounded-xs font-medium text-accent-text underline-offset-[3px] hover:underline focus-visible:outline-2 focus-visible:outline-accent-text"
          onClick={onDropFilters}
        >
          Search without filters
        </button>
      )}
    </>
  );
}
