import { useRouter } from "@tanstack/react-router";
import { useEffect } from "react";

import type { WorkspaceSummary } from "@/api/types";
import { quickOpen } from "@/lib/quick-open";

/**
 * The quick switcher belongs to a workspace, whose pages it finds. Asked for on a screen outside
 * one, as the account's and the server's are, it is shown in the workspace the person used last:
 * the request stands while the app goes there. Somebody who is in no workspace has nothing to find.
 */
export function useSwitcherAnywhere(home: WorkspaceSummary | undefined, inWorkspace: boolean) {
  const router = useRouter();
  const slug = home?.slug;
  useEffect(() => {
    const follow = () => {
      if (!quickOpen.get().open || inWorkspace) return;
      if (slug === undefined) quickOpen.close();
      else void router.navigate({ to: "/w/$slug", params: { slug } });
    };
    follow();
    return quickOpen.subscribe(follow);
  }, [router, slug, inWorkspace]);
}
