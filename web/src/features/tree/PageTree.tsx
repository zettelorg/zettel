import { useParams } from "@tanstack/react-router";
import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type MouseEvent,
  type PointerEvent,
} from "react";

import type { PageId, Space } from "@/api/types";
import { useMe, useWorkspace } from "@/app/session";
import { useMediaQuery } from "@/lib/useMediaQuery";
import { ContextMenu, showToast } from "@/ui";

import { DropLine } from "./DropLine";
import { stepMove, stillThere, type RowList, type Step } from "./drop-target";
import { parentKey, parentOf, type Tree } from "./model";
import { pageIdOf } from "./page-ref";
import { useSpaces } from "./places";
import { hasMenu, RowMenu } from "./row-menu";
import { flatten, indexRows, type ItemRow, type PageRow, type Row } from "./rows";
import { GroupRowView, LabelRowView, PageRowView, type RowEvents } from "./sidebar-rows";
import type { TreeView } from "./store";
import { useLive, useTreeView } from "./tree";
import { TreeList, useRowHeight, type RowSlot } from "./TreeList";
import { TreeStatus } from "./TreeStatus";
import { useTreeCommands } from "./use-tree-commands";
import { useTreeDrag } from "./use-tree-drag";
import type { TreeUi } from "./use-tree-ui";

const pageKey = (id: PageId) => parentKey({ in: "page", page_id: id });

/** The page on screen, from the address. */
function useCurrentPage(): PageId | null {
  const { pageRef } = useParams({ strict: false });
  return pageRef === undefined ? null : pageIdOf(pageRef);
}

/** Opens what the page on screen is in, once per page, so that its row can be seen. */
function useUnfoldTo(tree: Tree, current: PageId | null, unfold: TreeUi["unfold"]) {
  const shown = useRef<PageId | null>(null);
  const node = current === null ? undefined : tree.byId.get(current);
  useEffect(() => {
    if (node === undefined) {
      if (current === null) shown.current = null;
      return;
    }
    if (shown.current === node.id) return;
    shown.current = node.id;
    const above = tree.ancestors(node.id);
    unfold({
      pages: above.map(({ id }) => pageKey(id)),
      groups: [parentKey(parentOf(above[0] ?? node))],
    });
  }, [tree, node, current, unfold]);
}

/** The menu of the row that was last asked for one. One menu serves every row. */
function useRowMenu(
  list: RowList,
  focus: (key: string) => void,
  take: (key: string) => void,
  /** Whether the row is of a page the server has not made yet. */
  unmade: (row: ItemRow) => boolean,
) {
  const [state, setState] = useState<{ key: string | null; open: boolean }>({
    key: null,
    open: false,
  });
  const row = state.key === null ? null : itemAt(list, state.key);

  /** Lets the menu open only on a row that has one, and notes which. */
  const onContextMenu = (event: MouseEvent) => {
    const element = event.target instanceof Element ? event.target.closest("[data-row]") : null;
    const asked = itemAt(list, element?.getAttribute("data-row") ?? "");
    if (asked === null || !hasMenu(asked) || unmade(asked)) {
      event.stopPropagation();
      return;
    }
    focus(asked.key);
    setState({ key: asked.key, open: true });
  };
  const onOpenChange = (open: boolean) => {
    setState((was) => ({ ...was, open }));
    const { key } = state;
    if (open || key === null) return;
    // A menu that closes gives focus back to what it was opened on, which is not always the row.
    // Unless a field or a dialog has taken it by then, the row gets it.
    requestAnimationFrame(() => {
      const active = document.activeElement;
      const onRow = active?.closest("[role=treeitem], [role=dialog], [role=alertdialog]") != null;
      if (active === null || active === document.body || !onRow) {
        take(key);
      }
    });
  };
  /** The button on a row opens the same menu, below itself. */
  const openAt = useCallback((_key: string, button: HTMLElement) => {
    const { left, bottom } = button.getBoundingClientRect();
    button.dispatchEvent(
      new MouseEvent("contextmenu", {
        bubbles: true,
        cancelable: true,
        clientX: left,
        clientY: bottom,
      }),
    );
  }, []);
  return { row, openKey: state.open ? state.key : null, onContextMenu, onOpenChange, openAt };
}

function itemAt(list: RowList, key: string): ItemRow | null {
  const row = list.rows[list.index.get(key) ?? -1];
  return row === undefined || row.kind === "label" ? null : row;
}

interface LoadedProps {
  ui: TreeUi;
  view: TreeView;
  spaces: readonly Space[];
}

function LoadedTree({ ui, view, spaces }: LoadedProps) {
  const me = useMe().user_id;
  const { role } = useWorkspace();
  const { tree, pending } = view;
  const rowsNow = useMemo<RowList>(() => {
    const rows = flatten(tree, { spaces, me }, ui.toggled);
    return { tree, rows, index: indexRows(rows) };
  }, [tree, spaces, me, ui.toggled]);
  // While a row is dragged the rows stand still: the page under the pointer stays the page that
  // was aimed at, whatever others change meanwhile. What they changed shows when it is let go.
  const [held, setHeld] = useState<RowList | null>(null);
  const list = held ?? rowsNow;
  const current = useCurrentPage();
  useUnfoldTo(tree, current, ui.unfold);

  const rowHeight = useRowHeight();
  const frame = useRef<HTMLDivElement>(null);
  const commands = useTreeCommands(ui);
  /** The keyboard's way of dragging: one step among the rows as they are now. */
  const step = (row: PageRow, by: Step) => {
    commands.move(row, stepMove(list, row, by));
  };
  const menu = useRowMenu(
    list,
    ui.focus,
    ui.take,
    (row) => row.kind === "page" && pending.get(row.node.id) === "create",
  );
  // A name field belongs to the row it was opened on. When that page is taken away the field
  // goes for good, also if the page comes back.
  const { renaming, rename } = ui;
  useEffect(() => {
    if (renaming !== null && !rowsNow.index.has(renaming)) rename(null);
  }, [renaming, rename, rowsNow]);
  const drag = useTreeDrag(
    list,
    useCallback(
      () => frame.current?.querySelector<HTMLElement>("[role=tree]")?.parentElement ?? null,
      [],
    ),
    {
      onStart: (key) => {
        ui.focus(key);
        setHeld(rowsNow);
      },
      onDrop: (row, drop) => {
        // The drop was aimed at the rows as they stood. It is made in the tree as it is now.
        if (stillThere(rowsNow, row, drop)) commands.move(row, drop);
        else
          showToast({
            title: "That place is no longer there.",
            description: "The page was not moved.",
          });
      },
      onEnd: (key) => {
        setHeld(null);
        // A drag leaves focus on nothing. The keys go on from the page that was dragged.
        ui.take(key);
      },
    },
  );
  const on = useMemo<RowEvents>(
    () => ({ ...commands.rows, menu: menu.openAt, attach: drag.attach }),
    [commands.rows, menu.openAt, drag.attach],
  );
  const dropOn = drag.mark !== null && "on" in drag.mark ? drag.mark.on : null;
  // A finger points at nothing before it touches, so every row keeps its buttons there.
  const touch = useMediaQuery("(pointer: coarse)");
  const [pointed, setPointed] = useState<string | null>(null);
  const onPointerOver = (event: PointerEvent) => {
    const over = event.target instanceof Element ? event.target.closest("[data-row]") : null;
    setPointed(over?.getAttribute("data-row") ?? null);
  };
  const currentKey = current === null ? null : pageKey(current);

  const draw = (row: Row, { style, tabIndex }: RowSlot) => {
    const tabStop = tabIndex === 0;
    const buttons = touch || tabStop || row.key === pointed || row.key === menu.openKey;
    const placed = { top: Number(style.top), height: Number(style.height), tabStop, buttons, on };
    switch (row.kind) {
      case "label":
        return <LabelRowView key={row.key} row={row} top={placed.top} height={placed.height} />;
      case "group":
        return <GroupRowView key={row.key} row={row} drop={row.key === dropOn} {...placed} />;
      case "page":
        return (
          <PageRowView
            key={row.key}
            row={row}
            current={row.key === currentKey}
            pending={pending.get(row.node.id) ?? null}
            renaming={row.key === ui.renaming}
            drop={row.key === dropOn}
            dragged={row.key === drag.source}
            menu={row.key === menu.openKey}
            {...placed}
          />
        );
    }
  };

  return (
    <ContextMenu
      menu={<RowMenu row={menu.row} on={{ ...commands.menu, step }} sharing={role !== "guest"} />}
      onOpenChange={menu.onOpenChange}
      className="flex min-h-0 flex-1 flex-col"
    >
      {/* The menu belongs to the rows. Elsewhere the browser's own opens, as it always does. */}
      <div
        ref={frame}
        role="presentation"
        onContextMenu={menu.onContextMenu}
        onPointerOver={onPointerOver}
        className="flex min-h-0 flex-1 flex-col"
      >
        <TreeList
          label="Pages"
          list={list}
          focused={ui.focused ?? currentKey}
          take={ui.taking}
          onFocus={ui.focus}
          onToggle={ui.toggle}
          onIntent={(intent) => {
            if (intent.do === "step") step(intent.row, intent.step);
            else commands.intent(intent);
          }}
          reveal={currentKey === null ? null : { key: currentKey, token: currentKey }}
          overlay={<DropLine mark={drag.mark} rowHeight={rowHeight} />}
        >
          {draw}
        </TreeList>
      </div>
    </ContextMenu>
  );
}

/** What the sidebar says below the tree when the tree is not the whole story. */
function TreeNotice({ view, spaces }: { view: TreeView; spaces: readonly Space[] }) {
  if (!view.complete) {
    return (
      <p className="px-2 py-1.5 text-xs text-pretty text-ink-muted">
        This workspace has more pages than the sidebar can list. Some are missing here.
      </p>
    );
  }
  if (view.tree.byId.size > 0) return null;
  return (
    <p className="px-2 py-1.5 text-sm text-pretty text-ink-muted">
      {spaces.length === 0
        ? "Nothing has been shared with you yet."
        : "No pages yet. “New page” starts the first one."}
    </p>
  );
}

/**
 * The pages of the workspace in the sidebar. What the person did to the tree, such as which rows
 * are open, comes from `ui`, which outlives this component: on a narrow screen the sidebar is
 * only there while it is open.
 */
export function PageTree({ ui }: { ui: TreeUi }) {
  const view = useTreeView();
  const spaces = useSpaces();
  const { store } = useLive();
  if (!view.loaded || spaces === undefined) {
    return <TreeStatus failed={view.failed} onRetry={store.reload} />;
  }
  return (
    <div className="my-1 flex min-h-40 flex-1 flex-col">
      <LoadedTree ui={ui} view={view} spaces={spaces} />
      <TreeNotice view={view} spaces={spaces} />
    </div>
  );
}
