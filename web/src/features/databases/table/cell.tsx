import { GripVertical, PanelRightOpen } from "lucide-react";
import { useEffect, useRef, useState, type PointerEvent } from "react";

import type { GroupKey, PageId, PropertyValue } from "@/api/types";
import {
  type Onward,
  readTitle,
  TextEditor,
  TITLE,
  useCellEditing,
  ValueEditor,
  ValueView,
  valueText,
} from "@/features/properties";
import { atLeastLevel } from "@/features/sharing";
import { PageGlyph } from "@/features/tree";
import { cx, Icon, IconButton } from "@/ui";

import type { Column } from "../columns";
import { RowMenu } from "../row-menu";
import { useTable } from "./context";
import { rowKey } from "./lines";

export interface CellState {
  isActive: boolean;
  /** It is one of several that are marked. */
  isMarked: boolean;
  /** Somebody is writing in it: what the editor begins with. */
  editing: { start: string | null } | null;
}

interface CellProps extends CellState {
  id: PageId;
  set: GroupKey;
  column: Column;
  index: number;
}

/** The editor in a cell. */
function CellEditor({ id, set, column, editing }: CellProps) {
  const { desk, sheet, view, seen, onDone } = useTable();
  const [base] = useState(() => view.valueOf(id, column.id));
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const row = view.rowOf(id);
  const kind = column.property?.kind ?? "text";
  const title = row?.title ?? "";
  const name = `${column.property?.name ?? "Name"} of ${title === "" ? "a new row" : title}`;
  const heard = useCellEditing(desk.writes, { page: id, column: column.id, kind, base });
  const common = {
    ...heard,
    value: base,
    now: () => sheet.view().valueOf(id, column.id),
    start: editing?.start ?? null,
    label: name,
    onEnd: (onward: Onward) => onDone({ line: rowKey(set, id), column: column.id }, onward),
  };
  return (
    <div ref={setAnchor} className="absolute inset-0">
      {column.property === null ? (
        <TextEditor {...common} lines="one" read={readTitle} />
      ) : (
        anchor !== null && (
          <ValueEditor {...common} property={column.property} seen={seen} anchor={anchor} />
        )
      )}
    </div>
  );
}

function Title({ id, set, isHandle }: Pick<CellProps, "id" | "set"> & { isHandle: boolean }) {
  const { desk, editable, isTouched, view, marked, onOpen, movesOf, onBack } = useTable();
  const title = valueText(view.valueOf(id, TITLE)) || "Untitled";
  const isNameless = view.valueOf(id, TITLE) === null;
  return (
    <>
      {isHandle && (
        <span aria-hidden="true" className="db-grip db-offer">
          <Icon icon={GripVertical} size="xs" />
        </span>
      )}
      <PageGlyph icon={view.rowOf(id)?.icon ?? null} kind={view.rowOf(id)?.kind ?? "page"} />
      <bdi
        className={cx("min-w-0 flex-1 truncate pl-1.5 font-medium", isNameless && "text-ink-faint")}
      >
        {title}
      </bdi>
      <RowMenu
        desk={desk}
        id={id}
        title={title}
        editable={editable}
        marked={marked}
        onOpen={() => onOpen(id)}
        moves={movesOf({ id, set })}
        onBack={onBack}
        isQuiet={!isTouched}
      />
      <IconButton
        icon={PanelRightOpen}
        size="sm"
        tabIndex={-1}
        label={`Open ${title}`}
        // A press on the button is none on the cell.
        onPointerUp={(event) => event.stopPropagation()}
        onClick={() => onOpen(id)}
        className="db-offer bg-canvas pointer-coarse:hidden"
      />
    </>
  );
}

const unticked: PropertyValue = { kind: "checkbox", ticked: false };

/** What a cell shows. A checkbox that nobody has touched is there to be pressed all the same. */
function Shown({ value, column }: { value: PropertyValue | null; column: Column }) {
  const isBox = column.property?.kind === "checkbox";
  return (
    <span className="db-value">
      <ValueView value={value ?? (isBox ? unticked : null)} />
    </span>
  );
}

/** A row is dragged by the cell of its name, by whoever may change it. Who has no pointer finds the same in its menu. */
function useHandle({ id, set, index, editing }: CellProps) {
  const { view, editable, drag } = useTable();
  const { attachRow } = drag;
  const box = useRef<HTMLDivElement>(null);
  const isHandle =
    index === 0 &&
    editable &&
    // A field keeps the pointer for its text.
    editing === null &&
    atLeastLevel(view.rowOf(id)?.level ?? "view", "edit");
  useEffect(
    () => (isHandle && box.current !== null ? attachRow(box.current, set, id) : undefined),
    [isHandle, attachRow, set, id],
  );
  return { ref: box, "data-handle": isHandle || undefined };
}

/** One cell of a row: its value, or the editor over it. */
export function CellBox(props: CellProps) {
  const { id, set, column, index, isActive, isMarked, editing } = props;
  const { sheet, view, editable, onCell, onReach } = useTable();
  const handle = useHandle(props);
  const cell = { line: rowKey(set, id), column: column.id };
  const { property, width } = column;
  const value = view.valueOf(id, column.id);
  const press = (event: PointerEvent) => {
    // What opens from the cell is drawn elsewhere, and a press there comes by here as well.
    const isHere = event.target instanceof Node && event.currentTarget.contains(event.target);
    if (event.button !== 0 || !isHere) return;
    onCell(cell, { extends: event.shiftKey });
  };
  return (
    <div
      {...handle}
      role="gridcell"
      aria-colindex={index + 1}
      // The buttons in it have names of their own, and are not a part of this one.
      aria-label={index === 0 ? valueText(value) || "Untitled" : undefined}
      data-row={index === 0 ? (sheet.pageOf(id) ?? id) : undefined}
      aria-selected={isMarked || isActive}
      aria-readonly={!editable}
      tabIndex={isActive ? 0 : -1}
      data-active={isActive || undefined}
      onFocus={(event) => {
        if (event.target === event.currentTarget) onReach(cell);
      }}
      onPointerUp={press}
      onMouseDown={(event) => {
        // A press with Shift marks cells, and no text.
        if (event.shiftKey) event.preventDefault();
      }}
      style={{ width }}
      data-editing={editing !== null || undefined}
      className={cx(
        "db-cell",
        index === 0 && "db-pinned",
        isMarked && "db-marked",
        property?.kind === "number" && "justify-end",
      )}
    >
      {index === 0 ? (
        <Title id={id} set={set} isHandle={handle["data-handle"] === true} />
      ) : (
        <Shown value={value} column={column} />
      )}
      {editing !== null && <CellEditor {...props} />}
    </div>
  );
}
