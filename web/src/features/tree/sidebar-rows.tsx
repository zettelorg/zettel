import { ChevronRight, Ellipsis, Plus } from "lucide-react";
import { memo, useEffect, useId, useRef, type MouseEvent, type ReactNode } from "react";

import { pagePath } from "@/api/page-ref";
import type { PageNode, ParentRef } from "@/api/types";
import { cx, Icon } from "@/ui";

import { UNTITLED } from "./names";
import type { PendingKind } from "./pending";
import { RenameField } from "./RenameField";
import {
  GroupGlyph,
  indentOf,
  PageGlyph,
  PublicMark,
  RowActions,
  RowButton,
  RowTitle,
  treeRow,
  Twisty,
} from "./row-parts";
import { placeIn, type GroupRow, type LabelRow, type PageRow } from "./rows";
import { isSelectable } from "./selection";
import { itemProps } from "./TreeList";
import type { UnsavedTitle } from "./unsaved-titles";

/** What the rows of the sidebar tell their owner. One object for all rows, the same on every draw. */
export interface RowEvents {
  /** The address of the workspace, for the links. */
  slug: string;
  toggle: (key: string) => void;
  /** The row's menu is wanted, at this button. */
  menu: (key: string, button: HTMLElement) => void;
  /** A new page is wanted in `parent`, which is the row `key`. */
  add: (key: string, parent: ParentRef) => void;
  renamed: (row: PageRow, renamed: UnsavedTitle | null) => void;
  /** Makes the row's element something to drag and to drop on. */
  attach: (element: HTMLElement, key: string) => () => void;
}

interface Placed {
  top: number;
  height: number;
  /** Whether Tab stops on this row. */
  tabStop: boolean;
  /**
   * Whether the row's buttons are in the document: when it is pointed at, focused or touched.
   * They are hidden otherwise, and a row is drawn faster without them.
   */
  buttons: boolean;
  on: RowEvents;
}

/** Makes the row's element something to drag and to drop on, for as long as it is drawn. */
function useAttached(on: RowEvents, key: string) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const element = ref.current;
    return element === null ? undefined : on.attach(element, key);
  }, [on, key]);
  return ref;
}

/** What a row on which a page can be dropped looks like while one is held over it. */
const dropOn = "data-drop:bg-accent-soft data-drop:text-ink";

/** A selected row. The bar at its edge tells it from the row of the page on screen, also without colour. */
const picked =
  "aria-selected:bg-accent-soft aria-selected:text-ink aria-selected:before:absolute aria-selected:before:inset-y-1 aria-selected:before:left-0 aria-selected:before:w-0.5 aria-selected:before:rounded-full aria-selected:before:bg-accent";

const slotOf = ({ top, height, tabStop }: Placed, indent: number) =>
  ({
    style: { top, height, paddingLeft: indentOf(indent) },
    tabIndex: tabStop ? 0 : -1,
  }) as const;

export function LabelRowView({ row, top, height }: { row: LabelRow; top: number; height: number }) {
  return (
    <div
      aria-hidden="true"
      style={{ top, height }}
      className={cx(
        "absolute inset-x-0 flex px-2 text-xs text-ink-faint",
        row.is === "heading" ? "items-end pb-1.5 font-semibold" : "items-center",
      )}
    >
      <span className="truncate">{row.text}</span>
    </div>
  );
}

export interface GroupRowProps extends Placed {
  row: GroupRow;
  /** A page is held over it and would land in it. */
  drop: boolean;
  /** The row's menu is open. */
  menu: boolean;
}

/** A team space is a row like a page. The private space and what was shared are headings. */
export const GroupRowView = memo(function GroupRowView({
  row,
  drop,
  menu,
  ...placed
}: GroupRowProps) {
  const { on } = placed;
  const ref = useAttached(on, row.key);
  const heading = row.group !== "team";
  const place = placeIn(row);
  const add = () => {
    if (place !== null) on.add(row.key, place);
  };
  return (
    <div
      {...itemProps(row, slotOf(placed, 0))}
      ref={ref}
      aria-label={row.name}
      data-drop={drop || undefined}
      data-menu={menu || undefined}
      className={cx(treeRow, dropOn, heading && "items-end pb-1.5 pl-2 text-xs font-semibold")}
    >
      {!heading && <Twisty twist={row.twist} onToggle={() => on.toggle(row.key)} />}
      <GroupGlyph row={row} />
      <span className={cx("min-w-0 truncate", !heading && "flex-1 font-medium text-ink")}>
        {row.name}
      </span>
      {heading && <SectionTwist open={row.twist !== "closed"} />}
      {place !== null && placed.buttons && (
        <RowActions>
          <RowButton
            icon={Ellipsis}
            label={`More for ${row.name}`}
            onClick={(event) => on.menu(row.key, event.currentTarget)}
          />
          <RowButton icon={Plus} label={`New page in ${row.name}`} onClick={add} />
        </RowActions>
      )}
    </div>
  );
});

/** A heading says that it is closed. That it can be closed, it says when pointed at. */
function SectionTwist({ open }: { open: boolean }) {
  return (
    <span className="flex flex-1 items-center">
      <Icon
        icon={ChevronRight}
        size="xs"
        className={cx(
          "transition-transform",
          open &&
            "rotate-90 opacity-0 group-hover/row:opacity-100 group-focus-visible/row:opacity-100",
        )}
      />
    </span>
  );
}

export interface PageRowProps extends Placed {
  row: PageRow;
  /** The page is the one on screen. */
  current: boolean;
  pending: PendingKind | null;
  renaming: boolean;
  drop: boolean;
  /** The row is one of those that are selected. */
  selected: boolean;
  /** The row is being dragged. */
  dragged: boolean;
  /** The row's menu is open. */
  menu: boolean;
}

/** The link of a page. A page that is still being made has no address yet. */
function PageLink({ node, slug, made }: { node: PageNode; slug: string; made: boolean }) {
  const content = (
    <>
      <PageGlyph icon={node.icon} kind={node.kind} />
      <RowTitle title={node.title} />
    </>
  );
  const className = "flex h-full min-w-0 flex-1 items-center gap-1.5 outline-none";
  if (!made) return <span className={className}>{content}</span>;
  // A plain link, and not the router's: a row is drawn on every scroll. The tree hears the click.
  return (
    <a href={pagePath(slug, node)} tabIndex={-1} draggable={false} className={className}>
      {content}
    </a>
  );
}

function PageButtons({ row, on }: { row: PageRow; on: RowEvents }): ReactNode {
  const name = row.node.title || UNTITLED;
  const place = placeIn(row);
  const menu = (event: MouseEvent<HTMLElement>) => on.menu(row.key, event.currentTarget);
  return (
    <RowActions>
      <RowButton icon={Ellipsis} label={`More for ${name}`} onClick={menu} />
      {place !== null && (
        <RowButton
          icon={Plus}
          label={`${row.node.kind === "database" ? "New row" : "New page"} in ${name}`}
          onClick={() => on.add(row.key, place)}
        />
      )}
    </RowActions>
  );
}

export const PageRowView = memo(function PageRowView(props: PageRowProps) {
  const { row, on, pending, renaming } = props;
  const { node } = row;
  const ref = useAttached(on, row.key);
  const mark = useId();
  return (
    <div
      {...itemProps(row, slotOf(props, row.indent))}
      ref={ref}
      aria-label={node.title || UNTITLED}
      aria-describedby={node.is_public ? mark : undefined}
      aria-current={props.current ? "page" : undefined}
      aria-selected={isSelectable(row) ? props.selected : undefined}
      aria-busy={pending !== null || undefined}
      data-drop={props.drop || undefined}
      data-menu={props.menu || undefined}
      className={cx(treeRow, picked, dropOn, props.dragged && "opacity-40")}
    >
      <Twisty twist={row.twist} onToggle={() => on.toggle(row.key)} />
      {renaming ? (
        <>
          <PageGlyph icon={node.icon} kind={node.kind} />
          <RenameField
            page={node.id}
            title={node.title}
            onDone={(renamed) => on.renamed(row, renamed)}
          />
        </>
      ) : (
        <>
          <PageLink node={node} slug={on.slug} made={pending !== "create"} />
          {node.is_public && <PublicMark id={mark} />}
          {pending !== "create" && props.buttons && <PageButtons row={row} on={on} />}
        </>
      )}
    </div>
  );
});
