import type { AnyRouter } from "@tanstack/react-router";
import { useRouter } from "@tanstack/react-router";
import { useMemo } from "react";

import type { ParentRef } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { showToast } from "@/ui";

import type { TreeActions } from "./actions";
import type { Drop } from "./drop-target";
import { parentKey } from "./model";
import { pagePath, pageRef } from "./page-ref";
import type { MenuEvents } from "./row-menu";
import type { ItemRow, PageRow } from "./rows";
import type { RowEvents } from "./sidebar-rows";
import type { KeyIntent } from "./tree-keys";
import { useTreeActions } from "./use-tree-actions";
import type { TreeUi } from "./use-tree-ui";

export interface TreeCommands {
  rows: Omit<RowEvents, "attach" | "menu">;
  /** All of the menu but the steps up and down, which depend on the rows as they are. */
  menu: Omit<MenuEvents, "step">;
  /** What Enter, a click and F2 do. */
  intent: (intent: Extract<KeyIntent, { do: "activate" | "rename" }>) => void;
  /** A page was dropped, or moved a step: `null` when there is nowhere to go. */
  move: (row: PageRow, drop: Drop | null) => void;
}

/** What the commands are carried out with. The same objects for as long as the workspace is. */
interface Tools {
  actions: TreeActions;
  router: AnyRouter;
  slug: string;
  ui: Pick<TreeUi, "toggle" | "unfold" | "rename" | "move" | "share">;
}

/** Opens the row of `parent`, so that what was put into it is seen. */
export function unfolding(parent: ParentRef) {
  const key = parentKey(parent);
  return parent.in === "page" ? { pages: [key], groups: [] } : { pages: [], groups: [key] };
}

function add({ actions, ui }: Tools, parent: ParentRef): void {
  ui.unfold(unfolding(parent));
  actions.create.mutate({ parent, order: { to: "last" } });
}

function move({ actions, ui }: Tools, row: PageRow, drop: Drop | null): void {
  if (drop === null) return;
  // Wherever the page goes, it stays in sight: a closed page it is put into opens.
  ui.unfold(unfolding(drop.parent));
  actions.move.mutate({ page: row.node.id, parent: drop.parent, order: drop.order });
}

async function duplicate({ actions }: Tools, row: PageRow): Promise<void> {
  const copy = await actions.duplicate.mutateAsync({ page: row.node.id, subpages: "all" });
  const skipped = copy.skipped_restricted;
  if (skipped === 0) return;
  const pages =
    skipped === 1 ? "1 restricted page below it was" : `${skipped} restricted pages below it were`;
  showToast({ title: "Copied", description: `${pages} left out of the copy.` });
}

const linkTo = ({ slug }: Tools, row: PageRow) =>
  new URL(pagePath(slug, row.node), window.location.href);

async function copyLink(tools: Tools, row: PageRow): Promise<void> {
  try {
    await navigator.clipboard.writeText(linkTo(tools, row).href);
    showToast({ title: "Link copied" });
  } catch {
    showToast({ title: "The link could not be copied.", tone: "danger" });
  }
}

function activate({ router, slug, ui }: Tools, row: ItemRow): void {
  if (row.kind === "group") {
    if (row.twist !== "none") ui.toggle(row.key);
    return;
  }
  void router.navigate({ to: "/w/$slug/p/$pageRef", params: { slug, pageRef: pageRef(row.node) } });
}

function rowEvents(tools: Tools): TreeCommands["rows"] {
  const { actions, ui } = tools;
  return {
    slug: tools.slug,
    toggle: ui.toggle,
    add: (_key, parent) => {
      add(tools, parent);
    },
    renamed: (row, title) => {
      ui.rename(null);
      if (title !== null && title !== row.node.title) {
        actions.rename.mutate({ page: row.node.id, title });
      }
    },
  };
}

function menuEvents(tools: Tools): TreeCommands["menu"] {
  const { actions, ui } = tools;
  return {
    openInTab: (row) => void window.open(linkTo(tools, row), "_blank", "noopener"),
    copyLink: (row) => void copyLink(tools, row),
    share: (row) => ui.share(row.node.id),
    add: (row) => {
      if (row.kind === "page") add(tools, { in: "page", page_id: row.node.id });
      else if (row.self.in === "space") add(tools, row.self);
    },
    // The menu gives focus back as it closes. The field must take it after that, or lose it.
    rename: (row) => setTimeout(() => ui.rename(row.key), 0),
    // A failure is said by whoever shows failed requests.
    duplicate: (row) => void duplicate(tools, row).catch(() => undefined),
    moveTo: (row) => ui.move(row.node.id),
    trash: (row) => actions.trash.mutate({ page: row.node.id }),
  };
}

function commands(tools: Tools): TreeCommands {
  return {
    rows: rowEvents(tools),
    menu: menuEvents(tools),
    intent: (intent) => {
      if (intent.do === "activate") activate(tools, intent.row);
      else tools.ui.rename(intent.row.key);
    },
    move: (row, drop) => {
      move(tools, row, drop);
    },
  };
}

/**
 * Everything the sidebar's tree can be asked to do, by pointer, key or menu, carried out through
 * the tree's actions. The functions are the same on every draw, so a row is drawn again only
 * when it changed itself.
 */
export function useTreeCommands(ui: TreeUi): TreeCommands {
  const actions = useTreeActions();
  const router = useRouter();
  const { slug } = useWorkspace();
  const { toggle, unfold, rename, move: moveTo, share } = ui;
  return useMemo(
    () => commands({ actions, router, slug, ui: { toggle, unfold, rename, move: moveTo, share } }),
    [actions, router, slug, toggle, unfold, rename, moveTo, share],
  );
}
