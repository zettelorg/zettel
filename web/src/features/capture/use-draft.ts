import { useRef, useState } from "react";

import type { WorkspaceSummary } from "@/api/types";

import { EMPTY, readDraft, writeDraft, type Draft } from "./draft";

export interface DraftStore {
  draft: Draft;
  /** Changes a part of it, and keeps the whole in this browser. */
  change: (changes: Partial<Draft>) => void;
  /** For the note that is a page now. */
  clear: () => void;
}

/** The draft as it was left, without a page that was begun in a workspace the person has left. */
function left(workspaces: readonly WorkspaceSummary[]): Draft {
  const draft = readDraft();
  const reachable = workspaces.some(({ id }) => id === draft.begun?.workspace);
  return reachable ? draft : { ...draft, begun: null };
}

/**
 * The draft of the screen. Every change is kept in the browser at once, and not when the screen
 * is drawn next: what a request brings is kept also when its screen is gone by then.
 */
export function useDraft(workspaces: readonly WorkspaceSummary[]): DraftStore {
  const [draft, setDraft] = useState(() => left(workspaces));
  const latest = useRef(draft);
  const set = (next: Draft) => {
    latest.current = next;
    writeDraft(next);
    setDraft(next);
  };
  return {
    draft,
    change: (changes) => {
      set({ ...latest.current, ...changes });
    },
    clear: () => {
      set(EMPTY);
    },
  };
}
