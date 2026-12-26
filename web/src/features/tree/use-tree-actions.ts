import { useQueryClient } from "@tanstack/react-query";
import { useRouter } from "@tanstack/react-router";
import { useMemo } from "react";

import { errorMessage } from "@/api/errors";
import { LOOK_FIRST, UNKNOWN } from "@/api/outcome";
import { useWorkspace } from "@/app/session";
import { showToast } from "@/ui";

import { treeActions, type TreeActions } from "./actions";
import { pageRef } from "./page-ref";
import { useLive } from "./tree";

/**
 * The changes to the pages of the workspace on screen: `const { rename } = useTreeActions()`, then
 * `rename.mutate({ page, title })`. Each is shown in the tree at once, and undone there when the
 * server refuses it. The same object as long as the workspace is the same.
 */
export function useTreeActions(): TreeActions {
  const client = useQueryClient();
  const router = useRouter();
  const { slug } = useWorkspace();
  const { workspace, store, asking } = useLive();
  return useMemo(
    () =>
      treeActions({
        client,
        workspace,
        store,
        opened: (node) =>
          void router.navigate({
            to: "/w/$slug/p/$pageRef",
            params: { slug, pageRef: pageRef(node) },
          }),
        // A question waits its turn behind the ones before it. A newer one about the same page
        // takes the place of the older, which that move has made pointless.
        ask: (move) => asking.set([...asking.get().filter(({ page }) => page !== move.page), move]),
        refused: (error) => showToast({ title: errorMessage(error), tone: "danger" }),
        // Not "failed": nobody knows. It stays until it is read.
        lost: () =>
          showToast({ title: UNKNOWN, description: LOOK_FIRST, tone: "danger", timeout: 0 }),
      }),
    [client, router, slug, workspace, store, asking],
  );
}
