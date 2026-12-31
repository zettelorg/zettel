import { useRouter } from "@tanstack/react-router";
import { useEffect, useMemo, useState } from "react";

import { makesSpaces } from "@/api/spaces";
import type { PageId, WorkspaceRole } from "@/api/types";
import { signOut, useMe, useWorkspace } from "@/app/session";
import { useNewPagePlaces } from "@/features/tree";
import { newSpace } from "@/lib/new-space";
import { useTheme } from "@/ui";

import { actionIds, effects, foundBy, type Action, type ActionId, type Offer } from "./actions";

/** The way to make a page is a new function at each drawing. An action calls the last one. */
class Latest {
  #run: ((title?: string) => void) | undefined;

  set(run: ((title?: string) => void) | undefined): void {
    this.#run = run;
  }

  run = (title?: string): void => {
    this.#run?.(title);
  };
}

/**
 * The two places a new page can go, each with a way to make it that stays the same function, and
 * the name of the place, or `null` where the person may not write.
 */
function usePlaces(onScreen: PageId | null) {
  const { here, home } = useNewPagePlaces(onScreen);
  const [makers] = useState(() => ({ here: new Latest(), home: new Latest() }));
  useEffect(() => {
    makers.here.set(here?.make);
    makers.home.set(home?.make);
  });
  return { makers, here: here?.name ?? null, home: home?.name ?? null };
}

/** Who sends invites: the settings show their page to the same roles, and the server decides. */
const invites = {
  owner: true,
  admin: true,
  member: false,
  guest: false,
} as const satisfies Record<WorkspaceRole, boolean>;

const newPageIn = (place: string | null, { run }: Latest) =>
  place === null ? null : { label: `New page in ${place}`, run: () => run() };

/**
 * The actions the person can run here, in the order they are listed: the fixed ones, then one for
 * each of their other workspaces. The list is the same object until one of them is added, removed
 * or renamed.
 */
export function useActions(onScreen: PageId | null): readonly Action[] {
  const router = useRouter();
  const { id, slug, role } = useWorkspace();
  const { workspaces } = useMe();
  const { resolved, setPreference } = useTheme();
  const { makers, here, home } = usePlaces(onScreen);
  const mayInvite = invites[role];

  return useMemo(() => {
    const other = resolved === "dark" ? "light" : "dark";
    const fixed = {
      // Where one is comes first; the row says where, and so who will be able to read the page.
      new_page_here: newPageIn(here, makers.here),
      new_page: newPageIn(home, makers.home),
      new_space: makesSpaces[role] ? { label: "New space…", run: () => newSpace.ask(id) } : null,
      home: {
        label: "Home",
        run: () => void router.navigate({ to: "/w/$slug", params: { slug } }),
      },
      settings: {
        label: "Settings",
        run: () => void router.navigate({ to: "/w/$slug/settings", params: { slug } }),
      },
      invite: mayInvite
        ? {
            label: "Invite people",
            run: () => void router.navigate({ to: "/w/$slug/settings/invites", params: { slug } }),
          }
        : null,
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
      return action === null
        ? []
        : [{ id, words: foundBy(id, action.label), effect: effects[id], ...action }];
    });
    const elsewhere: Action[] = workspaces
      .filter((workspace) => workspace.slug !== slug)
      .map((workspace) => ({
        id: `workspace:${workspace.slug}`,
        label: `Go to ${workspace.name}`,
        words: `go to ${workspace.name} workspace switch`,
        effect: "opens",
        run: () => void router.navigate({ to: "/w/$slug", params: { slug: workspace.slug } }),
      }));
    return [...own, ...elsewhere];
  }, [makers, here, home, id, mayInvite, resolved, role, router, setPreference, slug, workspaces]);
}

/**
 * The places a page called what was typed can be made in: inside the page on screen, for a reader
 * who may edit it, and where the person keeps their own. None for a reader who may write nowhere.
 * The same list until a place comes, goes or is called something else.
 */
export function useOffers(onScreen: PageId | null): readonly Offer[] {
  const { makers, here, home } = usePlaces(onScreen);
  return useMemo(() => {
    const offer = (id: Offer["id"], place: string | null, { run }: Latest): Offer[] =>
      place === null ? [] : [{ id, place, make: run }];
    return [
      ...offer("new_named_here", here, makers.here),
      ...offer("new_named", home, makers.home),
    ];
  }, [makers, here, home]);
}
