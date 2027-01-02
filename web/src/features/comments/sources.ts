import { useMemo } from "react";

import type { NamedInComments, UserId } from "@/api/types";
import { useMe, useWorkspace } from "@/app/session";
import type { BlockSources } from "@/features/blocks";
import { pagePath, useTree } from "@/features/tree";

/**
 * What the comments of a page do not say themselves, because it depends on who reads them: they
 * hold ids only. People are named as far as the answers with the comments named them, so
 * somebody who has left is "somebody". The titles of linked pages are those of the tree, so a page
 * that the reader may not open has none. A comment has no files, and a link in it to another site
 * is one like any other: the people of the workspace wrote it.
 */
export function useSources(named: readonly NamedInComments[]): BlockSources {
  const state = useTree();
  const tree = state.status === "ready" ? state.tree : null;
  const { slug } = useWorkspace();
  const me = useMe();
  const names = useMemo(() => {
    const all = new Map<UserId, string>([[me.user_id, me.display_name]]);
    for (const { people } of named) {
      for (const person of people) all.set(person.user_id, person.display_name);
    }
    return all;
  }, [me.user_id, me.display_name, named]);
  return useMemo<BlockSources>(
    () => ({
      page: (id) => {
        const node = tree?.byId.get(id);
        return node === undefined
          ? null
          : { title: node.title, icon: node.icon, href: pagePath(slug, node) };
      },
      person: (id) => names.get(id) ?? null,
      mentioned: () => null,
      file: () => null,
      kind: () => null,
      leaving: () => "plain",
    }),
    [tree, slug, names],
  );
}
