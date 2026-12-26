import { useRouter } from "@tanstack/react-router";
import { useEffect, useMemo, useState } from "react";

import { useWorkspace } from "@/app/session";
import { useNewPage } from "@/features/tree";
import { useTheme } from "@/ui";

import { actionIds, type Action, type ActionId } from "./actions";

/** The way to make a page is a new function at each drawing. An action calls the last one. */
class Latest {
  #run: (() => void) | null = null;

  set(run: (() => void) | null): void {
    this.#run = run;
  }

  run = (): void => {
    this.#run?.();
  };
}

/**
 * The actions the person can run here, in the order they are listed. The list is the same object
 * until one of them is added, removed or renamed.
 */
export function useActions(): readonly Action[] {
  const router = useRouter();
  const { slug } = useWorkspace();
  const { resolved, setPreference } = useTheme();
  const newPage = useNewPage();
  const [makePage] = useState(() => new Latest());
  useEffect(() => {
    makePage.set(newPage);
  });
  const mayWrite = newPage !== null;

  return useMemo(() => {
    const other = resolved === "dark" ? "light" : "dark";
    const all = {
      new_page: mayWrite ? { id: "new_page", label: "New page", run: makePage.run } : null,
      settings: {
        id: "settings",
        label: "Settings",
        run: () => void router.navigate({ to: "/w/$slug/settings", params: { slug } }),
      },
      trash: {
        id: "trash",
        label: "Trash",
        run: () => void router.navigate({ to: "/w/$slug/trash", params: { slug } }),
      },
      theme: {
        id: "theme",
        label: other === "dark" ? "Dark theme" : "Light theme",
        run: () => {
          setPreference(other);
        },
      },
    } as const satisfies Record<ActionId, Action | null>;
    return actionIds.flatMap((id) => all[id] ?? []);
  }, [makePage, mayWrite, resolved, router, setPreference, slug]);
}
