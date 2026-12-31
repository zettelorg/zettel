import { ArrowDown, ArrowUp, Ellipsis, PanelRightOpen, Trash2 } from "lucide-react";
import { useRef, useState, type PointerEvent } from "react";

import { errorMessage } from "@/api/errors";
import { asPageTitle } from "@/api/single-line";
import type { GroupKey, PageId, PropertyValue } from "@/api/types";
import {
  cellOf,
  type Change,
  type Onward,
  TextEditor,
  TITLE,
  ValueEditor,
  ValueView,
  valueText,
} from "@/features/properties";
import { PageGlyph } from "@/features/tree";
import { cx, IconButton, Menu, MenuItem, showToast } from "@/ui";

import type { Column } from "../columns";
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

/** Reads the text of a title: any text is one, on one line. */
const readTitle = (text: string) => {
  const title = asPageTitle(text);
  const value: PropertyValue | null = title === "" ? null : { kind: "text", text: title };
  return { is: "value", value } as const;
};

/**
 * The editor in a cell. What was there when it was opened is what may be replaced: if somebody else has written there
 * meanwhile, both are told.
 */
function CellEditor({ id, set, column, editing }: CellProps) {
  const { desk, view, seen, onDone } = useTable();
  const [base] = useState(() => view.valueOf(id, column.id));
  const last = useRef(base);
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const row = view.rowOf(id);
  const cell = cellOf(id, column.id);
  const kind = column.property?.kind ?? "text";
  const title = row?.title ?? "";
  const name = `${column.property?.name ?? "Name"} of ${title === "" ? "a new row" : title}`;
  const change = (next: PropertyValue | null): Change => ({
    page: id,
    column: column.id,
    kind,
    base: last.current,
    next,
  });
  const common = {
    value: base,
    start: editing?.start ?? null,
    label: name,
    onTyped: (text: string | null) => desk.writes.typing(cell, text),
    onSave: (next: PropertyValue | null) => {
      void desk.writes.write(change(next));
      last.current = next;
    },
    onWrong: (text: string, why: string) =>
      desk.writes.hold({ ...change({ kind: "text", text }) }, { is: "wrong", why }),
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

/** What can be done with a row as a whole. */
function RowMenu({ id, title }: { id: PageId; title: string }) {
  const { desk, editable, onOpen, onShift, onBack } = useTable();
  return (
    <Menu
      onOpenChange={(open) => {
        // The button is none of the places that the arrows go to.
        if (!open) requestAnimationFrame(onBack);
      }}
      trigger={
        <IconButton
          icon={Ellipsis}
          size="sm"
          tabIndex={-1}
          data-row-menu
          label={`Actions for ${title}`}
          onPointerUp={(event) => event.stopPropagation()}
          className="db-offer bg-canvas pointer-coarse:hidden"
        />
      }
    >
      <MenuItem icon={PanelRightOpen} shortcut="Ctrl ↵" onClick={() => onOpen(id)}>
        Open
      </MenuItem>
      {editable && onShift !== null && (
        <>
          <MenuItem icon={ArrowUp} shortcut="Alt ↑" onClick={() => onShift(-1)}>
            Move up
          </MenuItem>
          <MenuItem icon={ArrowDown} shortcut="Alt ↓" onClick={() => onShift(1)}>
            Move down
          </MenuItem>
        </>
      )}
      {editable && (
        <MenuItem
          icon={Trash2}
          tone="danger"
          onClick={() => {
            desk.trash(id).then(
              () => showToast({ title: `“${title}” is in the trash`, tone: "success" }),
              (error: unknown) =>
                showToast({
                  title: `“${title}” was not moved to the trash`,
                  description: errorMessage(error),
                  tone: "danger",
                }),
            );
          }}
        >
          Move to trash
        </MenuItem>
      )}
    </Menu>
  );
}

function Title({ id }: { id: PageId }) {
  const { view, onOpen } = useTable();
  const title = valueText(view.valueOf(id, TITLE)) || "Untitled";
  const isNameless = view.valueOf(id, TITLE) === null;
  return (
    <>
      <PageGlyph icon={view.rowOf(id)?.icon ?? null} />
      <bdi
        className={cx("min-w-0 flex-1 truncate pl-1.5 font-medium", isNameless && "text-ink-faint")}
      >
        {title}
      </bdi>
      <RowMenu id={id} title={title} />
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

/** One cell of a row: its value, or the editor over it. */
export function CellBox(props: CellProps) {
  const { id, set, column, index, isActive, isMarked, editing } = props;
  const { view, editable, onCell, onReach } = useTable();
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
      role="gridcell"
      aria-colindex={index + 1}
      aria-selected={isMarked || isActive}
      aria-readonly={!editable}
      tabIndex={isActive ? 0 : -1}
      data-active={isActive || undefined}
      onFocus={(event) => {
        if (!isActive && event.target === event.currentTarget) onReach(cell);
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
      {index === 0 ? <Title id={id} /> : <Shown value={value} column={column} />}
      {editing !== null && <CellEditor {...props} />}
    </div>
  );
}
