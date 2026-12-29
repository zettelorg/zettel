import { useCallback, useMemo, useState } from "react";

import type { PageId, WorkspaceId } from "@/api/types";
import { readStored, writeStored } from "@/lib/storage";

import { nothing, type Selection } from "./selection";

/** How many rows are remembered as opened or closed. Beyond that the oldest are forgotten. */
const MOST_TOGGLED = 2000;

function readToggled(name: string): ReadonlySet<string> {
  try {
    const saved: unknown = JSON.parse(readStored(name) ?? "[]");
    const keys = Array.isArray(saved) ? saved : [];
    return new Set(keys.filter((key) => typeof key === "string"));
  } catch {
    return new Set();
  }
}

/** Which rows a change opens, and which it closes. Pages are closed and spaces open by themselves. */
export interface Unfold {
  /** Keys of pages to open. */
  pages: readonly string[];
  /** Keys of spaces and sections to open. */
  groups: readonly string[];
}

/**
 * What the person did to the tree that is not in the tree itself: which rows are open, where
 * focus is, which pages are selected, which is being renamed or moved. It is kept by a component that stays, because
 * the sidebar does not: on a narrow screen it exists only while it is open. Which rows are open
 * is also kept in this browser, per workspace, until sign-out.
 */
export function useTreeUi(workspace: WorkspaceId) {
  const name = `tree-open:${workspace}`;
  const [toggled, setToggled] = useState(() => readToggled(name));
  const [focused, focus] = useState<string | null>(null);
  const [renaming, rename] = useState<string | null>(null);
  const [moving, move] = useState<readonly PageId[] | null>(null);
  const [selection, select] = useState<Selection>(nothing);
  const [sharing, share] = useState<PageId | null>(null);
  const [taking, setTaking] = useState(0);
  /** Gives focus to the row `key`, wherever focus is now: after a dialog or a menu has closed. */
  const take = useCallback((key: string) => {
    focus(key);
    setTaking((count) => count + 1);
  }, []);

  const change = useCallback(
    (next: (now: ReadonlySet<string>) => ReadonlySet<string>) => {
      setToggled((now) => {
        const keys = [...next(now)].slice(-MOST_TOGGLED);
        writeStored(name, JSON.stringify(keys));
        return new Set(keys);
      });
    },
    [name],
  );

  const toggle = useCallback(
    (key: string) => {
      change((now) => {
        const next = new Set(now);
        if (!next.delete(key)) next.add(key);
        return next;
      });
    },
    [change],
  );

  const unfold = useCallback(
    ({ pages, groups }: Unfold) => {
      change((now) => {
        const done = pages.every((key) => now.has(key)) && !groups.some((key) => now.has(key));
        if (done) return now;
        const next = new Set(now);
        for (const key of pages) next.add(key);
        for (const key of groups) next.delete(key);
        return next;
      });
    },
    [change],
  );

  return useMemo(
    () => ({
      toggled,
      toggle,
      unfold,
      focused,
      focus,
      renaming,
      rename,
      moving,
      move,
      selection,
      select,
      sharing,
      share,
      taking,
      take,
    }),
    [toggled, toggle, unfold, focused, renaming, moving, selection, sharing, taking, take],
  );
}

export type TreeUi = ReturnType<typeof useTreeUi>;
