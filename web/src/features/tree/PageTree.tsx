import { useParams } from "@tanstack/react-router";
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type MouseEvent,
  type PointerEvent,
} from "react";

import { pageIdOf } from "@/api/page-ref";
import type { PageId, Space } from "@/api/types";
import { canEdit, makesSpaces, ownSpace } from "@/api/spaces";
import { useMe, useWorkspace } from "@/app/session";
import { newSpace } from "@/lib/new-space";
import { useMediaQuery } from "@/lib/useMediaQuery";
import { ContextMenu, showToast } from "@/ui";

import { focusStill } from "@/lib/focus";
import { SpacesMenu } from "./about-spaces";
import { DropLine } from "./DropLine";
import { stepMove, stillThere, type RowList, type Step } from "./drop-target";
import { parentKey, parentOf, type Tree } from "./model";
import { useSpaces } from "./places";
import { hasMenu, RowMenu, SeveralMenu } from "./row-menu";
import { flatten, indexRows, type ItemRow, type PageRow, type Row } from "./rows";
import { nothing } from "./selection";
import { GroupRowView, LabelRowView, PageRowView, type RowEvents } from "./sidebar-rows";
import type { TreeView } from "./store";
import { useLive, useTreeView } from "./tree";
import { focusRow, TreeList, useRowHeight, type RowSlot } from "./TreeList";
import { TreeStatus } from "./TreeStatus";
import { useSelecting } from "./use-selecting";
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

/** What of the tree's state the menu of a row needs. */
type MenuUi = Pick<TreeUi, "focus" | "take" | "renaming">;

/**
 * The menu of the row that was last asked for one. One menu serves every row.
 *
 * Where focus goes when it closes is decided here, in the drawing that closes it, and by nobody
 * else: the menu itself gives it back to nothing. The title field has it when "Rename" opened
 * one. Otherwise what the menu was opened on has it, the row or its button. A dialog that an
 * entry opens takes it from there, and gives it back there. Nothing of this waits for a frame or
 * a timer, which come in no promised order.
 */
function useRowMenu(
  list: RowList,
  { focus, take, renaming }: MenuUi,
  /** Whether the row is of a page the server has not made yet. */
  unmade: (row: ItemRow) => boolean,
  /** The menu is about to open on the row `key`. */
  onAsk: (key: string) => void,
) {
  const [state, setState] = useState<{ key: string | null; open: boolean }>({
    key: null,
    open: false,
  });
  const row = state.key === null ? null : itemAt(list, state.key);
  /** The button the menu was opened at, when it was one. */
  const at = useRef<HTMLElement | null>(null);
  /** The row whose menu has closed, until focus is given to something. */
  const closed = useRef<string | null>(null);

  /** Lets the menu open only on a row that has one, and notes which. */
  const onContextMenu = (event: MouseEvent) => {
    const target = event.target instanceof Element ? event.target : null;
    const asked = itemAt(list, target?.closest("[data-row]")?.getAttribute("data-row") ?? "");
    if (asked === null || !hasMenu(asked) || unmade(asked)) {
      event.stopPropagation();
      return;
    }
    at.current = target?.closest<HTMLElement>("button") ?? null;
    closed.current = null;
    focus(asked.key);
    onAsk(asked.key);
    setState({ key: asked.key, open: true });
  };
  const onOpenChange = (open: boolean) => {
    if (!open) closed.current = state.key;
    setState((was) => ({ ...was, open }));
  };
  useLayoutEffect(() => {
    const key = closed.current;
    if (state.open || key === null) return;
    closed.current = null;
    if (renaming !== null) return;
    if (at.current?.isConnected === true) focusStill(at.current);
    // A row that is gone has a neighbour, which the list finds.
    else if (!focusRow(key)) take(key);
  }, [state.open, renaming, take]);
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
  const { id, role } = useWorkspace();
  const { tree, pending, complete } = view;
  const rowsNow = useMemo<RowList>(() => {
    const rows = flatten(
      tree,
      { spaces, me, makesSpaces: makesSpaces[role], isCut: !complete },
      ui.toggled,
    );
    return { tree, rows, index: indexRows(rows) };
  }, [tree, spaces, me, role, complete, ui.toggled]);
  // While a row is dragged the rows stand still: the page under the pointer stays the page that
  // was aimed at, whatever others change meanwhile. What they changed shows when it is let go.
  const [held, setHeld] = useState<RowList | null>(null);
  const list = held ?? rowsNow;
  const current = useCurrentPage();
  useUnfoldTo(tree, current, ui.unfold);

  const currentKey = current === null ? null : pageKey(current);
  const selected = useSelecting(ui, list, currentKey);

  const rowHeight = useRowHeight();
  const frame = useRef<HTMLDivElement>(null);
  const commands = useTreeCommands(ui);
  /** The keyboard's way of dragging: one step among the rows as they are now. */
  const step = (row: PageRow, by: Step) => {
    commands.move([row], stepMove(list, row, by));
  };
  const menu = useRowMenu(
    list,
    ui,
    (row) => row.kind === "page" && pending.get(row.node.id) === "create",
    selected.leaveFor,
  );
  // A name field belongs to the row it was opened on. When that page is taken away the field
  // goes for good, also if the page comes back.
  const { renaming, rename, focus } = ui;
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
        focus(key);
        selected.leaveFor(key);
        setHeld(rowsNow);
      },
      meant: selected.meant,
      onDrop: (rows, drop) => {
        // The drop was aimed at the rows as they stood. It is made in the tree as it is now.
        if (rows.every((row) => stillThere(rowsNow, row, drop))) commands.move(rows, drop);
        else
          showToast({
            title: "That place is no longer there.",
            description:
              rows.length === 1 ? "The page was not moved." : "The pages were not moved.",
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
  const isDragged = (key: string) =>
    drag.source === key || (drag.source !== null && selected.has(drag.source) && selected.has(key));

  const draw = (row: Row, { style, tabIndex }: RowSlot) => {
    const tabStop = tabIndex === 0;
    const buttons = touch || tabStop || row.key === pointed || row.key === menu.openKey;
    const placed = { top: Number(style.top), height: Number(style.height), tabStop, buttons, on };
    switch (row.kind) {
      case "label":
        return <LabelRowView key={row.key} row={row} top={placed.top} height={placed.height} />;
      case "group":
        return (
          <GroupRowView
            key={row.key}
            row={row}
            drop={row.key === dropOn}
            menu={row.key === menu.openKey}
            {...placed}
          />
        );
      case "page":
        return (
          <PageRowView
            key={row.key}
            row={row}
            current={row.key === currentKey}
            pending={pending.get(row.node.id) ?? null}
            renaming={row.key === ui.renaming}
            drop={row.key === dropOn}
            selected={selected.has(row.key)}
            dragged={isDragged(row.key)}
            menu={row.key === menu.openKey}
            {...placed}
          />
        );
    }
  };

  const events = { ...commands.menu, step };
  const asked = menu.row;
  const isAboutAll = asked?.kind === "page" && selected.keys.size > 1 && selected.has(asked.key);
  return (
    <ContextMenu
      menu={
        isAboutAll ? (
          <SeveralMenu keys={selected.keys} rows={selected.meant(asked)} on={events} />
        ) : (
          <RowMenu
            row={asked}
            on={events}
            sharing={role !== "guest"}
            newSpace={makesSpaces[role] ? () => newSpace.ask(id) : null}
          />
        )
      }
      onOpenChange={menu.onOpenChange}
      returnFocus={false}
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
          selecting={selected}
          onIntent={(intent) => {
            // A page that is opened by itself is what the person goes on with.
            if (intent.do === "activate" && intent.row.kind === "page") ui.select(nothing);
            if (intent.do === "step") step(intent.row, intent.step);
            else commands.intent(intent);
          }}
          reveal={currentKey === null ? null : { key: currentKey, token: currentKey }}
          above={
            // The heading is the first row, and stands still among those that are drawn.
            list.rows[0]?.kind === "label" && (
              <span className="absolute top-0 right-1 flex h-row items-end pb-0.5">
                <SpacesMenu />
              </span>
            )
          }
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
  const me = useMe().user_id;
  if (!view.complete) {
    return (
      <p className="px-2 py-1.5 text-xs text-pretty text-ink-muted">
        This workspace has more pages than the sidebar can list. Some are missing here.
      </p>
    );
  }
  if (view.tree.byId.size > 0) return null;
  const inSpaces = spaces.some(({ kind, level }) => kind.kind === "team" && canEdit[level]);
  return (
    <p className="px-2 py-1.5 text-sm text-pretty text-ink-muted">
      {spaces.length === 0 && "Nothing has been shared with you yet."}
      {spaces.length > 0 &&
        (ownSpace(spaces, me) === undefined
          ? "No pages yet. “New page” starts the first one."
          : `“New page” starts a page in Private.${inSpaces ? " The + beside a space starts one there." : ""}`)}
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
