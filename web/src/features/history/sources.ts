import { useMemo } from "react";

import { routeUrl } from "@/api/route";
import type { Editor, UserId } from "@/api/types";
import { useMe } from "@/app/session";
import type { BlockSources } from "@/features/blocks";
import { pagePath, signOf, useTree } from "@/features/tree";

import type { Where } from "./queries";

/**
 * What the blocks of an older version need to know of today, for a member of the workspace: the
 * titles of linked pages are those of the tree, so a page that the reader may not open has none.
 * Files are fetched where the page keeps them, also one that only an older version shows. People
 * are named as far as the history itself has named them.
 */
export function useBlockSources(
  where: Where,
  slug: string,
  known: readonly Editor[],
): BlockSources {
  const state = useTree();
  const tree = state.status === "ready" ? state.tree : null;
  const me = useMe();
  const names = useMemo(() => {
    const all = new Map<UserId, string>([[me.user_id, me.display_name]]);
    for (const { person } of known) all.set(person.user_id, person.display_name);
    return all;
  }, [me.user_id, me.display_name, known]);
  return useMemo<BlockSources>(
    () => ({
      page: (id) => {
        const node = tree?.byId.get(id);
        return node === undefined
          ? null
          : {
              title: node.title,
              icon: node.icon,
              sign: signOf(node.kind),
              href: pagePath(slug, node),
            };
      },
      person: (id) => names.get(id) ?? null,
      // A member's text names people by their accounts.
      mentioned: () => null,
      // And is written by the people of their workspace: a link to another site is one like any other.
      leaving: () => "plain",
      // An older version is read to be compared: a file in it is a link.
      kind: () => null,
      file: (file_id, disposition) =>
        routeUrl("GET /api/workspaces/{workspace_id}/pages/{page_id}/files/{file_id}", {
          path: { ...where, file_id },
          query: { disposition },
        }).url,
    }),
    [tree, slug, names, where],
  );
}
