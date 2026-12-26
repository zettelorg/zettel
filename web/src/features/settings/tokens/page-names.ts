import { useQueries } from "@tanstack/react-query";

import { parseId } from "@/api/boundary";
import type { PageId, PageNode, ParentRef } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { pageQuery } from "@/features/sharing";
import { useTree } from "@/features/tree";

/** What is known of a page that a line of the activity is about. */
export type Named =
  /**
   * The person can open it. `trashed` when it is in the trash. `place` is what it is in now, or
   * `null` when the person may not know that.
   */
  | { known: "yes"; node: PageNode; place: ParentRef | null; trashed: boolean }
  /** It is gone, or the person cannot open it any more. */
  | { known: "no" }
  /** The line names none: a page that was to be made, and was not. */
  | { known: "unnamed" }
  /** Not looked up yet. */
  | { known: "not_yet" };

/** The pages that some lines are about: their subjects, and the pages that others were moved from. */
export interface About {
  subject: string | null;
  moved_from: ParentRef | null;
}

/** What a page is in, as a move names it. */
function placeOf({ placement, space_id }: PageNode): ParentRef | null {
  switch (placement.at) {
    case "root":
      return space_id === null ? null : { in: "space", space_id };
    case "child":
      return { in: "page", page_id: placement.parent_id };
    case "detached":
      return null;
  }
}

function idsOf(lines: readonly About[]): PageId[] {
  const ids = lines.flatMap(({ subject, moved_from }) => [
    parseId("PageId", subject ?? undefined),
    moved_from?.in === "page" ? moved_from.page_id : null,
  ]);
  return [...new Set(ids.filter((id) => id !== null))];
}

/**
 * Looks up the pages that lines of the activity are about, by id. The pages of the tree are known
 * already. The others, which are in the trash, gone or hidden, are asked for one by one, and only
 * once the tree is there, so that not every page is asked for while it loads. Give it only the
 * subjects that are pages: the id of a group reads the same.
 */
export function usePageNames(lines: readonly About[]): (id: string | null) => Named {
  const { id: workspace } = useWorkspace();
  const tree = useTree();
  const inTree = tree.status === "ready" ? tree.tree.byId : null;
  const missing = inTree === null ? [] : idsOf(lines).filter((id) => !inTree.has(id));
  const asked = useQueries({
    queries: missing.map((id) => ({
      ...pageQuery(workspace, id),
      staleTime: 60_000,
      // "Not found" is an answer here: the line then says that the page is gone.
      meta: { handles: "all" } as const,
    })),
  });
  return (id) => {
    if (id === null) return { known: "unnamed" };
    const page = parseId("PageId", id);
    if (page === null) return { known: "no" };
    const live = inTree?.get(page);
    if (live !== undefined) {
      return { known: "yes", node: live, place: placeOf(live), trashed: false };
    }
    const answer = asked[missing.indexOf(page)];
    if (answer === undefined || answer.isPending) return { known: "not_yet" };
    if (answer.data === undefined) return { known: "no" };
    const { node, state } = answer.data;
    return { known: "yes", node, place: placeOf(node), trashed: state.state === "trashed" };
  };
}
