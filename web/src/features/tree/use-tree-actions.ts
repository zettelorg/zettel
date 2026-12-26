import { useQueryClient } from "@tanstack/react-query";
import { useRouter } from "@tanstack/react-router";
import { useMemo } from "react";

import { errorMessage } from "@/api/errors";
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
        ask: asking.set,
        refused: (error) => showToast({ title: errorMessage(error), tone: "danger" }),
      }),
    [client, router, slug, workspace, store, asking],
  );
}
