import type { AnyRouter } from "@tanstack/react-router";
import { useRouter } from "@tanstack/react-router";
import { useMemo } from "react";

import { pagePath, pageRef } from "@/api/page-ref";
import type { PageKind, ParentRef } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { openTab } from "@/lib/windows";
import { showToast } from "@/ui";

import type { TreeActions } from "./actions";
import { movesTo } from "./drop-several";
import type { Drop } from "./drop-target";
import { parentKey } from "./model";
import { leftOutOfCopy } from "./names";
import type { MenuEvents } from "./row-menu";
import { placeIn, type ItemRow, type PageRow } from "./rows";
import { nothing, without } from "./selection";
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
  /** Pages were dropped, or one was moved a step: `null` when there is nowhere to go. */
  move: (rows: readonly PageRow[], drop: Drop | null) => void;
}

/** What the commands are carried out with. The same objects for as long as the workspace is. */
interface Tools {
  actions: TreeActions;
  router: AnyRouter;
  slug: string;
  ui: Pick<TreeUi, "toggle" | "unfold" | "rename" | "move" | "select" | "share">;
}

/** Opens the row of `parent`, so that what was put into it is seen. */
export function unfolding(parent: ParentRef) {
  const key = parentKey(parent);
  return parent.in === "page" ? { pages: [key], groups: [] } : { pages: [], groups: [key] };
}

function add({ actions, ui }: Tools, parent: ParentRef, kind: PageKind = "page"): void {
  ui.unfold(unfolding(parent));
  actions.create.mutate({ parent, order: { to: "last" }, kind });
}

const idsOf = (rows: readonly PageRow[]) => rows.map(({ node }) => node.id);

function move({ actions, ui }: Tools, rows: readonly PageRow[], drop: Drop | null): void {
  if (drop === null) return;
  // Wherever the pages go, they stay in sight: a closed page they are put into opens.
  ui.unfold(unfolding(drop.parent));
  actions.moveAll.mutate(movesTo(idsOf(rows), drop));
}

/**
 * Those that are gone are selected no more, also when somebody takes them out of the trash. What the
 * person has selected while the server was asked stays.
 */
async function trashAll(
  { actions, ui }: Tools,
  rows: readonly PageRow[],
  keys: ReadonlySet<string>,
): Promise<void> {
  await actions.trashAll.mutateAsync(idsOf(rows));
  ui.select((now) => without(now, keys));
}

async function duplicate({ actions }: Tools, row: PageRow): Promise<void> {
  const copy = await actions.duplicate.mutateAsync({ page: row.node.id, subpages: "all" });
  const leftOut = leftOutOfCopy(copy.skipped_restricted);
  if (leftOut !== null) showToast({ title: "Copied", description: leftOut });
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
    renamed: (row, renamed) => {
      ui.rename(null);
      if (renamed !== null && renamed.title !== row.node.title) {
        actions.rename.mutate({ page: row.node.id, ...renamed });
      }
    },
  };
}

function menuEvents(tools: Tools): TreeCommands["menu"] {
  const { actions, ui } = tools;
  return {
    openInTab: (row) => {
      openTab(linkTo(tools, row).href, () => {
        activate(tools, row);
      });
    },
    copyLink: (row) => void copyLink(tools, row),
    share: (row) => ui.share(row.node.id),
    add: (row) => {
      const place = placeIn(row);
      if (place !== null) add(tools, place);
    },
    addDatabase: (row) => {
      const place = placeIn(row);
      if (place !== null) add(tools, place, "database");
    },
    // In the drawing that closes the menu: its owner gives focus to the row unless the field is there.
    rename: (row) => ui.rename(row.key),
    // A failure is said by whoever shows failed requests.
    duplicate: (row) => void duplicate(tools, row).catch(() => undefined),
    moveTo: (rows) => ui.move(idsOf(rows)),
    trash: (row) => actions.trash.mutate({ page: row.node.id }),
    trashAll: (rows, keys) => void trashAll(tools, rows, keys).catch(() => undefined),
    letGo: () => ui.select(nothing),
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
    move: (rows, drop) => {
      move(tools, rows, drop);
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
  const { toggle, unfold, rename, move: moveTo, select, share } = ui;
  return useMemo(
    () =>
      commands({
        actions,
        router,
        slug,
        ui: { toggle, unfold, rename, move: moveTo, select, share },
      }),
    [actions, router, slug, toggle, unfold, rename, moveTo, select, share],
  );
}
