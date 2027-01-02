import { useRouter } from "@tanstack/react-router";
import { useEffect, useMemo, useRef } from "react";

import { sayNewDatabase } from "@/api/new-database";
import { request } from "@/api/request";
import type { PageId, PageNode } from "@/api/types";
import { useWorkspace } from "@/app/session";
import type { PageDirectory, PageEntry } from "@/editor";
import { pagePath, pageRef, type Tree, type TreeState, useTree } from "@/features/tree";

import { shownName } from "./names";
import { usePeople } from "./people";

/** How many pages a search in the text of a page offers. */
const OFFERED = 20;

function entryOf(tree: Tree, node: PageNode): PageEntry {
  const above = tree.ancestors(node.id).map(({ title }) => shownName(title));
  return {
    id: node.id,
    title: node.title,
    icon: node.icon,
    place: above.join(" / "),
    isDatabase: node.kind === "database",
  };
}

const byTitle = (a: PageNode, b: PageNode) => a.title.localeCompare(b.title);
/** Text of the same form compares as the times do. */
const byLastChange = (a: PageNode, b: PageNode) =>
  a.updated_at === b.updated_at ? 0 : a.updated_at < b.updated_at ? 1 : -1;

/** The pages that fit and whose title has every word of `query`. */
function found(tree: Tree, query: string, fits: (node: PageNode) => boolean): PageNode[] {
  const words = query.toLocaleLowerCase().split(/\s+/u).filter(Boolean);
  const all = [...tree.byId.values()].filter(fits);
  const [first] = words;
  if (first === undefined) {
    return all.sort((a, b) => byLastChange(a, b) || byTitle(a, b)).slice(0, OFFERED);
  }
  const rank = ({ title }: PageNode) => (title.toLocaleLowerCase().startsWith(first) ? 0 : 1);
  return all
    .filter(({ title }) => words.every((word) => title.toLocaleLowerCase().includes(word)))
    .sort((a, b) => rank(a) - rank(b) || byTitle(a, b))
    .slice(0, OFFERED);
}

/**
 * The pages whose title has every word of `query`, those that begin with it first. Without words,
 * the pages that were changed last.
 */
export const searchPages = (tree: Tree, query: string): PageEntry[] =>
  found(tree, query, () => true).map((node) => entryOf(tree, node));

/** The databases whose title has every word of `query`, each with where it is. */
export const databasesIn = (tree: Tree, query: string): { node: PageNode; place: string }[] =>
  found(tree, query, ({ kind }) => kind === "database").map((node) => ({
    node,
    place: entryOf(tree, node).place,
  }));

/** Why there is no database to choose. That there is none is said only by a tree that has every page. */
export function noDatabase(state: TreeState, query: string): string {
  if (state.status === "loading") return "The databases are still being loaded…";
  if (!state.complete)
    return "None was found. This workspace has more pages than can be searched here: some are missing.";
  return query.trim() === ""
    ? "There is no database that you can open yet."
    : "No database is called that.";
}

/**
 * The pages of the workspace as the text of a page needs them: for links to pages, whose titles
 * follow the tree. It is the same object for as long as the page is, so that the editor is not made
 * anew when a title changes: it hears of that through `subscribe`.
 */
export function usePageDirectory(page: PageId): PageDirectory {
  const state = useTree();
  const tree = state.status === "ready" ? state.tree : null;
  const { id: workspace, slug } = useWorkspace();
  const router = useRouter();
  const people = usePeople(page);
  const now = useRef(tree);
  const listeners = useRef(new Set<() => void>());
  useEffect(() => {
    now.current = tree;
    for (const listener of [...listeners.current]) listener();
  }, [tree]);
  return useMemo<PageDirectory>(() => {
    const nodeOf = (id: PageId) => now.current?.byId.get(id);
    return {
      find: (id) => {
        const node = nodeOf(id);
        return node === undefined || now.current === null ? null : entryOf(now.current, node);
      },
      subscribe: (listener) => {
        listeners.current.add(listener);
        return () => listeners.current.delete(listener);
      },
      search: (query) => (now.current === null ? [] : searchPages(now.current, query)),
      href: (id) => pagePath(slug, nodeOf(id) ?? { id, title: "" }),
      open: (id) => {
        const node = nodeOf(id) ?? { id, title: "" };
        void router.navigate({
          to: "/w/$slug/p/$pageRef",
          params: { slug, pageRef: pageRef(node) },
        });
      },
      // Not through the tree's own way of making a page: that one opens the new page, and this
      // one is made to be linked from the text that is being written.
      createSubpage: async () => {
        const made = await request("POST /api/workspaces/{workspace_id}/pages", {
          path: { workspace_id: workspace },
          body: { parent_page_id: page, title: "" },
        });
        return made.id;
      },
      createDatabase: async () => {
        const place = { parent: { in: "page", page_id: page }, order: { to: "last" } } as const;
        const made = await request("POST /api/workspaces/{workspace_id}/databases", {
          path: { workspace_id: workspace },
          body: sayNewDatabase(place, ""),
        });
        return made.id;
      },
      people,
    };
  }, [page, workspace, slug, router, people]);
}
