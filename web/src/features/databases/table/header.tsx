import { combine } from "@atlaskit/pragmatic-drag-and-drop/combine";
import {
  draggable,
  dropTargetForElements,
} from "@atlaskit/pragmatic-drag-and-drop/element/adapter";
import { ArrowDown, ArrowUp, Plus } from "lucide-react";
import { useEffect, useRef, useState, type PointerEvent, type ReactNode } from "react";

import { parseId } from "@/api/boundary";
import type { PropertyId, RowSort } from "@/api/types";
import { kinds, TITLE } from "@/features/properties";
import { cx, Icon, Menu, Popover } from "@/ui";

import { type Column, NARROWEST } from "../columns";

const COLUMN = "zettel:column";

interface ResizeProps {
  /** How wide the view has it: on a narrow screen it can be drawn narrower. */
  wide: number;
  onWidth: (width: number, isDone: boolean) => void;
}

/** The edge of a column, to pull at. The keyboard makes a column wider in its menu. */
function Edge({ wide, onWidth }: ResizeProps) {
  const from = useRef<{ x: number; wide: number; isPulled: boolean } | null>(null);
  const at = ({ clientX }: PointerEvent, isDone: boolean) => {
    const start = from.current;
    // A press that pulls at nothing changes nothing.
    if (start !== null && (start.isPulled || clientX !== start.x)) {
      start.isPulled = true;
      onWidth(Math.max(NARROWEST, start.wide + clientX - start.x), isDone);
    }
    if (isDone) from.current = null;
  };
  return (
    <span
      aria-hidden="true"
      onPointerDown={(event) => {
        event.preventDefault();
        event.stopPropagation();
        event.currentTarget.setPointerCapture(event.pointerId);
        from.current = { x: event.clientX, wide, isPulled: false };
      }}
      onPointerMove={(event) => at(event, false)}
      onPointerUp={(event) => at(event, true)}
      className="db-edge"
    />
  );
}

export interface HeaderCellProps extends ResizeProps {
  column: Column;
  index: number;
  width: number;
  isActive: boolean;
  sort: RowSort | undefined;
  /** What the menu of the column has. `null`: the reader can do nothing with it. */
  menu: ReactNode;
  mayMove: boolean;
  onDrop: (dragged: PropertyId, before: PropertyId) => void;
  /** The focus has come here, with a press or in another way. */
  onReach: () => void;
}

const face = "flex h-full w-full min-w-0 items-center gap-1.5 px-2.5 text-left outline-none";

function Look({ column: { property }, sort }: Pick<HeaderCellProps, "column" | "sort">) {
  return (
    <>
      {property !== null && <Icon icon={kinds[property.kind].icon} size="sm" />}
      <bdi className="min-w-0 truncate">{property?.name ?? "Name"}</bdi>
      {sort !== undefined && (
        <Icon icon={sort.direction === "ascending" ? ArrowUp : ArrowDown} size="sm" />
      )}
    </>
  );
}

/** The name of a column, which opens its menu, and which can be dragged to another place. */
export function HeaderCell({
  column,
  index,
  isActive,
  sort,
  width,
  wide,
  menu,
  mayMove,
  onWidth,
  onDrop,
  onReach,
}: HeaderCellProps) {
  const cell = useRef<HTMLDivElement>(null);
  const [isOver, setOver] = useState(false);
  const { id } = column;
  const now = useRef(onDrop);
  useEffect(() => {
    now.current = onDrop;
  });
  useEffect(() => {
    const element = cell.current;
    if (element === null || id === TITLE || !mayMove) return undefined;
    return combine(
      draggable({ element, getInitialData: () => ({ [COLUMN]: id }) }),
      dropTargetForElements({
        element,
        canDrop: ({ source }) => COLUMN in source.data && source.data[COLUMN] !== id,
        onDragEnter: () => setOver(true),
        onDragLeave: () => setOver(false),
        onDrop: ({ source }) => {
          setOver(false);
          const dragged = parseId("PropertyId", String(source.data[COLUMN]));
          if (dragged !== null) now.current(dragged, id);
        },
      }),
    );
  }, [id, mayMove]);
  return (
    <div
      ref={cell}
      role="columnheader"
      aria-colindex={index + 1}
      aria-sort={sort?.direction}
      onFocus={() => {
        if (!isActive) onReach();
      }}
      // Without a menu in it, it is itself where the keyboard goes.
      {...(menu === null && { tabIndex: isActive ? 0 : -1, "data-active": isActive || undefined })}
      style={{ width }}
      data-over={isOver || undefined}
      className={cx("db-head", id === TITLE && "db-pinned")}
    >
      {menu === null ? (
        <span className={face}>
          <Look column={column} sort={sort} />
        </span>
      ) : (
        <Menu
          trigger={
            <button
              type="button"
              tabIndex={isActive ? 0 : -1}
              data-active={isActive || undefined}
              className={cx(face, "db-name hover:bg-hover data-popup-open:bg-hover")}
            >
              <Look column={column} sort={sort} />
            </button>
          }
        >
          {menu}
        </Menu>
      )}
      <Edge wide={wide} onWidth={onWidth} />
    </div>
  );
}

/** Behind the last column: the way to one more. */
export function AddColumn({
  children,
  open,
  onOpenChange,
}: {
  children: ReactNode;
  open: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  return (
    <Popover
      open={open}
      onOpenChange={onOpenChange}
      aria-label="Add a column"
      className="w-72 p-1.5"
      trigger={
        <button
          type="button"
          aria-label="Add a column"
          className="flex h-full w-10 shrink-0 items-center justify-center text-ink-faint -outline-offset-2 hover:bg-hover hover:text-ink"
        >
          <Icon icon={Plus} />
        </button>
      }
    >
      {children}
    </Popover>
  );
}
