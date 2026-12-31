import { PanelRightOpen } from "lucide-react";
import { useRef, useState, type PointerEvent } from "react";

import { asPageTitle } from "@/api/single-line";
import type { GroupKey, PageId, PropertyValue } from "@/api/types";
import { isTicked } from "@/api/values";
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
import { cx, IconButton } from "@/ui";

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

function Title({ id }: { id: PageId }) {
  const { view, onOpen } = useTable();
  const title = valueText(view.valueOf(id, TITLE));
  return (
    <>
      <PageGlyph icon={view.rowOf(id)?.icon ?? null} />
      <bdi
        className={cx(
          "min-w-0 flex-1 truncate pl-1.5 font-medium",
          title === "" && "text-ink-faint",
        )}
      >
        {title || "Untitled"}
      </bdi>
      <IconButton
        icon={PanelRightOpen}
        size="sm"
        tabIndex={-1}
        label={`Open ${title || "Untitled"}`}
        onPointerDown={(event) => event.stopPropagation()}
        onClick={(event) => {
          event.stopPropagation();
          onOpen(id);
        }}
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
    if (event.button !== 0) return;
    onCell(cell, { extends: event.shiftKey });
  };
  return (
    <div
      role="gridcell"
      aria-colindex={index + 1}
      aria-selected={isMarked || isActive}
      aria-readonly={!editable}
      {...(property?.kind === "checkbox" && { "aria-checked": isTicked(value) })}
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
