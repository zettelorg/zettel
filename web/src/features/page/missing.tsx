import { notFound, useRouter, useRouterState } from "@tanstack/react-router";
import { useLayoutEffect } from "react";

import type { PageId } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { pageRef } from "@/features/tree";

export interface MissingProps {
  /** The page the address names, or `null` when it names none. */
  id: PageId | null;
  /** The part of the address that stands for the page. */
  address: string;
}

/**
 * Stands where a page is not, or no longer: deleted, never there, or not shared with the reader.
 * It shows the app's "not found" screen, the same for each of them.
 *
 * An address holds the title of its page for people to read. A page that was taken away must
 * leave nothing behind, so the address is first replaced by one without the title: in the address
 * bar, and in the entry of the browser's history that Back leads to.
 *
 * Not while the person is on their way to another screen, as to the trash after they deleted the
 * page: replacing the address then would be a navigation of its own, and theirs would be dropped.
 */
export function Missing({ id, address }: MissingProps) {
  const router = useRouter();
  const { slug } = useWorkspace();
  const bare = id === null ? address : pageRef({ id, title: "" });
  const clean = address === bare;
  // The screen that says "not found" starts anew when a navigation ends, and would lose the focus
  // it took: it is shown once the router has come to rest at the bare address.
  const arrived = useRouterState({
    select: ({ status, location, resolvedLocation }) =>
      status === "idle" && resolvedLocation?.pathname === location.pathname,
  });

  useLayoutEffect(() => {
    if (clean || !arrived) return;
    void router.navigate({
      to: "/w/$slug/p/$pageRef",
      params: { slug, pageRef: bare },
      replace: true,
    });
  }, [router, slug, bare, clean, arrived]);

  if (clean && arrived) throw notFound();
  // Empty for a moment, until the address is the bare one.
  return null;
}
