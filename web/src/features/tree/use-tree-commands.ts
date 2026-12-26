import { useRouter } from "@tanstack/react-router";
import { useEffect, useMemo, useRef } from "react";

import type { ParentRef } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { showToast } from "@/ui";

import { stepMove, type Drop, type RowList, type Step } from "./drop-target";
import { parentKey } from "./model";
import { pageRef } from "./page-ref";
import type { MenuEvents } from "./row-menu";
import type { ItemRow, PageRow } from "./rows";
import type { RowEvents } from "./sidebar-rows";
import type { KeyIntent } from "./tree-keys";
import { useTreeActions } from "./use-tree-actions";
import type { TreeUi } from "./use-tree-ui";

/** Opens the row `key`, so that what was put into it is seen. */
function unfolding(parent: ParentRef) {
  const key = parentKey(parent);
  return parent.in === "page" ? { pages: [key], groups: [] } : { pages: [], groups: [key] };
}

export interface TreeCommands {
  rows: Omit<RowEvents, "attach" | "menu">;
  menu: MenuEvents;
  /** What Enter, F2 and the arrows with Alt do. */
  intent: (intent: Exclude<KeyIntent, { do: "focus" | "toggle" }>) => void;
  /** A page was dropped. */
  drop: (row: PageRow, drop: Drop) => void;
}

/**
 * Everything the sidebar's tree can be asked to do, by pointer, key or menu, carried out through
 * the tree's actions. The functions are the same on every draw, so a row is drawn again only
 * when it changed itself.
 */
export function useTreeCommands(list: RowList, ui: TreeUi): TreeCommands {
  const actions = useTreeActions();
  const router = useRouter();
  const { slug } = useWorkspace();
  const now = useRef(list);
  useEffect(() => {
    now.current = list;
  });
  const { toggle, unfold, rename: setRenaming, move: setMoving } = ui;

  return useMemo(() => {
    const address = (row: PageRow) =>
      ({ to: "/w/$slug/p/$pageRef", params: { slug, pageRef: pageRef(row.node) } }) as const;
    const href = (row: PageRow) => new URL(router.buildLocation(address(row)).href, location.href);

    const add = (parent: ParentRef) => {
      unfold(unfolding(parent));
      actions.create.mutate({ parent, order: { to: "last" } });
    };
    const move = (row: PageRow, drop: Drop | null) => {
      if (drop === null) return;
      if ("on" in drop.mark && drop.mark.on !== row.key) unfold(unfolding(drop.parent));
      actions.move.mutate({ page: row.node.id, parent: drop.parent, order: drop.order });
    };
    const step = (row: PageRow, by: Step) => move(row, stepMove(now.current, row, by));
    const duplicate = async (row: PageRow) => {
      const copy = await actions.duplicate.mutateAsync({ page: row.node.id, subpages: "all" });
      const skipped = copy.skipped_restricted;
      if (skipped > 0) {
        const pages =
          skipped === 1
            ? "1 restricted page below it was"
            : `${skipped} restricted pages below it were`;
        showToast({ title: "Copied", description: `${pages} left out of the copy.` });
      }
    };
    const copyLink = (row: PageRow) =>
      navigator.clipboard.writeText(href(row).href).then(
        () => showToast({ title: "Link copied" }),
        () => showToast({ title: "The link could not be copied.", tone: "danger" }),
      );
    const activate = (row: ItemRow) => {
      if (row.kind === "page") void router.navigate(address(row));
      else if (row.twist !== "none") toggle(row.key);
    };

    return {
      rows: {
        slug,
        toggle,
        add: (_key, parent) => add(parent),
        renamed: (row, title) => {
          setRenaming(null);
          if (title !== null && title !== row.node.title) {
            actions.rename.mutate({ page: row.node.id, title });
          }
        },
      },
      menu: {
        openInTab: (row) => void window.open(href(row), "_blank", "noopener"),
        copyLink: (row) => void copyLink(row),
        add: (row) => {
          if (row.kind === "page") add({ in: "page", page_id: row.node.id });
          else if (row.self.in === "space") add(row.self);
        },
        // The menu gives focus back as it closes. The field must take it after that, or lose it.
        rename: (row) => setTimeout(() => setRenaming(row.key), 0),
        // A failure is said by whoever shows failed requests.
        duplicate: (row) => void duplicate(row).catch(() => undefined),
        moveTo: (row) => setMoving(row.node.id),
        step,
        trash: (row) => actions.trash.mutate({ page: row.node.id }),
      },
      intent: (intent) => {
        if (intent.do === "activate") activate(intent.row);
        else if (intent.do === "rename") setRenaming(intent.row.key);
        else step(intent.row, intent.step);
      },
      drop: move,
    };
  }, [actions, router, slug, toggle, unfold, setRenaming, setMoving]);
}
