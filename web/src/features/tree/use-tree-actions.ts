import { useQueryClient } from "@tanstack/react-query";
import { useRouter } from "@tanstack/react-router";
import { useMemo } from "react";

import { errorCode, errorMessage } from "@/api/errors";
import { LOOK_FIRST, UNKNOWN } from "@/api/outcome";
import { pageRef } from "@/api/page-ref";
import type { PageTitle } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { dismissToast, showToast } from "@/ui";

import { treeActions, type TreeActions } from "./actions";
import { useLive } from "./tree";
import { KEPT_HERE, sayUnsavedTitle } from "./unsaved-titles";

/** Said of a title that would have replaced one which its writer has not seen. */
const TAKEN = "Somebody else gave this page another title meanwhile";

let lostToast: string | null = null;

/**
 * Says that a change may or may not have been made: never that it failed. It stays until it is
 * read, and there is one of it however many answers were lost. One that had a typed title is said by
 * itself, with that title.
 */
function sayLost(error: unknown, typed: PageTitle | null): void {
  const isDone = errorCode(error) === "already_done";
  if (typed !== null) {
    if (isDone) sayUnsavedTitle(errorMessage(error), typed, "");
    else sayUnsavedTitle(UNKNOWN, typed, LOOK_FIRST);
    return;
  }
  if (lostToast !== null) dismissToast(lostToast);
  lostToast = showToast({
    ...(isDone ? { title: errorMessage(error) } : { title: UNKNOWN, description: LOOK_FIRST }),
    tone: "danger",
    timeout: 0,
  });
}

function sayRefused(error: unknown, typed: PageTitle | null): void {
  const why = errorMessage(error);
  if (typed === null) showToast({ title: why, tone: "danger" });
  else if (errorCode(error) === "title_changed")
    sayUnsavedTitle(TAKEN, typed, `${KEPT_HERE} You can choose there.`);
  else sayUnsavedTitle(why, typed, "");
}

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
        // A question waits its turn behind the ones before it, also behind one about the same
        // page: what is asked on screen never changes under the button. The second question
        // about a move comes right after its first, which is being answered just then.
        ask: (question) => {
          const waiting = asking.get();
          const first = waiting.findIndex((one) => one.batch === question.batch);
          const at = first < 0 ? waiting.length : first + 1;
          asking.set([...waiting.slice(0, at), question, ...waiting.slice(at)]);
        },
        refused: sayRefused,
        lost: sayLost,
      }),
    [client, router, slug, workspace, store, asking],
  );
}
