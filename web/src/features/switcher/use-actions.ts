import { useRouter } from "@tanstack/react-router";
import { useEffect, useMemo, useState } from "react";

import { signOut, useMe, useWorkspace } from "@/app/session";
import { useNewPage } from "@/features/tree";
import { useTheme } from "@/ui";

import { actionIds, otherWords, type Action, type ActionId } from "./actions";

/** The way to make a page is a new function at each drawing. An action calls the last one. */
class Latest {
  #run: ((title?: string) => void) | null = null;

  set(run: ((title?: string) => void) | null): void {
    this.#run = run;
  }

  run = (title?: string): void => {
    this.#run?.(title);
  };
}

/**
 * The actions the person can run here, in the order they are listed: the fixed ones, then one for
 * each of their other workspaces. The list is the same object until one of them is added, removed
 * or renamed.
 */
export function useActions(): readonly Action[] {
  const router = useRouter();
  const { slug } = useWorkspace();
  const { workspaces } = useMe();
  const { resolved, setPreference } = useTheme();
  const newPage = useNewPage();
  const [makePage] = useState(() => new Latest());
  useEffect(() => {
    makePage.set(newPage);
  });
  const mayWrite = newPage !== null;

  return useMemo(() => {
    const other = resolved === "dark" ? "light" : "dark";
    const fixed = {
      new_page: mayWrite ? { label: "New page", run: () => makePage.run() } : null,
      home: {
        label: "Home",
        run: () => void router.navigate({ to: "/w/$slug", params: { slug } }),
      },
      settings: {
        label: "Settings",
        run: () => void router.navigate({ to: "/w/$slug/settings", params: { slug } }),
      },
      trash: {
        label: "Trash",
        run: () => void router.navigate({ to: "/w/$slug/trash", params: { slug } }),
      },
      account: {
        label: "Your account",
        run: () => void router.navigate({ to: "/account/profile" }),
      },
      theme: {
        label: other === "dark" ? "Dark theme" : "Light theme",
        run: () => {
          setPreference(other);
        },
      },
      // A sign-out that fails leaves the page for the login page all the same.
      sign_out: { label: "Sign out", run: () => void signOut().catch(() => undefined) },
    } as const satisfies Record<ActionId, Pick<Action, "label" | "run"> | null>;
    const own: Action[] = actionIds.flatMap((id) => {
      const action = fixed[id];
      return action === null ? [] : [{ id, words: otherWords[id], ...action }];
    });
    const elsewhere: Action[] = workspaces
      .filter((workspace) => workspace.slug !== slug)
      .map((workspace) => ({
        id: `workspace:${workspace.slug}`,
        label: `Go to ${workspace.name}`,
        words: "workspace switch",
        run: () => void router.navigate({ to: "/w/$slug", params: { slug: workspace.slug } }),
      }));
    return [...own, ...elsewhere];
  }, [makePage, mayWrite, resolved, router, setPreference, slug, workspaces]);
}

/**
 * Makes a page called what was typed, or `null` for a reader who may write nowhere. The same
 * function for as long as that does not change.
 */
export function useMakeNamed(): ((title: string) => void) | null {
  const newPage = useNewPage();
  const [makePage] = useState(() => new Latest());
  useEffect(() => {
    makePage.set(newPage);
  });
  return newPage === null ? null : makePage.run;
}
