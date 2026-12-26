import { useQuery } from "@tanstack/react-query";
import { useRouter } from "@tanstack/react-router";

import type { PageNode, SubpageCopy } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { useFavouriteChange, useFavourites } from "@/features/home";
import { atLeastLevel } from "@/features/sharing";
import { copyPageLink, pageRef, spacesQuery, useTree, useTreeActions } from "@/features/tree";
import { showToast } from "@/ui";

import { called } from "./names";

/** What a copy left out, in words. */
function leftOut(skipped: number): { description: string } | null {
  if (skipped === 0) return null;
  const pages =
    skipped === 1
      ? "1 restricted page inside it was"
      : `${skipped} restricted pages inside it were`;
  return { description: `${pages} left out of the copy.` };
}

/**
 * Whether the page is among the reader's favourites, and the change of that. The list is the one
 * the workspace keeps next to the tree, so opening a page asks for nothing. The star follows the
 * server: the list is asked for again after every change, and a failure is said by name.
 */
function useFavorite(node: PageNode) {
  const { list } = useFavourites();
  const change = useFavouriteChange();
  // `undefined` until the list is there: the menu then offers neither.
  const is = list?.some(({ page_id }) => page_id === node.id);
  return {
    is,
    failures: change.failures,
    toggle: () => change.mutate({ change: is === true ? "remove" : "add", page: node }),
  };
}

/** Whether the reader may put a page next to this one, which is where a copy of it goes. */
function useMayAddBeside(node: PageNode): boolean {
  const { id } = useWorkspace();
  const tree = useTree();
  const spaces = useQuery({ ...spacesQuery(id), enabled: false }).data;
  const { placement } = node;
  switch (placement.at) {
    case "detached":
      return false;
    case "child": {
      const parent = tree.status === "ready" ? tree.tree.byId.get(placement.parent_id) : undefined;
      return parent !== undefined && atLeastLevel(parent.level, "edit");
    }
    case "root": {
      const space = spaces?.find((one) => one.id === node.space_id);
      return space !== undefined && atLeastLevel(space.level, "edit");
    }
  }
}

/** Everything the menu of a page can do, and what it may offer to this reader. */
export function usePageMenu(node: PageNode) {
  const { slug, role } = useWorkspace();
  const router = useRouter();
  const tree = useTree();
  const actions = useTreeActions();
  const favorite = useFavorite(node);
  const mayEdit = atLeastLevel(node.level, "edit");
  // The server refuses a guest who copies a restricted page, because nobody would have full
  // access to the copy, and a guest cannot see which pages are restricted. So a guest is not
  // offered what may only be refused.
  const mayCopy = useMayAddBeside(node) && role !== "guest";
  const inside = { in: "page", page_id: node.id } as const;
  const hasSubpages = tree.status === "ready" && tree.tree.childrenOf(inside).length > 0;
  const address = (page: Pick<PageNode, "id" | "title">) =>
    router.buildLocation({ to: "/w/$slug/p/$pageRef", params: { slug, pageRef: pageRef(page) } });

  /** Copies the page, opens the copy, and says what the copy lacks. */
  const duplicate = async (subpages: SubpageCopy) => {
    const copy = await actions.duplicate.mutateAsync({ page: node.id, subpages });
    showToast({
      title: `Copied ${called(node)}`,
      tone: "success",
      ...leftOut(copy.skipped_restricted),
    });
    await router.navigate({ href: address(copy.page.node).href });
  };

  return {
    mayEdit,
    mayCopy,
    hasSubpages,
    favorite,
    // A failure of these is said by whoever shows failed requests: here it must not go unheard.
    duplicate: (subpages: SubpageCopy) => void duplicate(subpages).catch(() => undefined),
    copyLink: () => void copyPageLink(slug, node),
    trash: () => actions.trash.mutate({ page: node.id }),
    move: actions.move,
  };
}

export type PageMenuState = ReturnType<typeof usePageMenu>;
