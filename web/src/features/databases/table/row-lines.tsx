import { ChevronRight, Plus } from "lucide-react";
import { useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";

import type { GroupKey, PageId, Property, RowsGroup } from "@/api/types";
import { type Onward, readTitle, TextEditor, TickMark, ValueView } from "@/features/properties";
import { Avatar, Icon, IconButton } from "@/ui";

import { newId } from "../desk-parts";
import { nameOfGroup } from "../group-name";
import { asWords } from "../rows/sheet";
import { CellBox } from "./cell";
import { useTable } from "./context";
import type { Cell } from "./cursor";
import type { Line } from "./lines";

/** Where the person is, for one line. */
export interface LineState {
  /** The place of the cell with the keyboard, or `null` if it is in another line. */
  active: number | null;
  /** The first and the last column that are marked in this line. */
  marked: readonly [number, number] | null;
  editing: { column: Cell["column"]; start: string | null } | null;
}

interface LineProps {
  index: number;
  style: CSSProperties;
  state: LineState;
}

function Frame({
  index,
  style,
  lineKey,
  children,
  isQuiet,
  row,
}: Pick<LineProps, "index" | "style"> & {
  lineKey: string;
  children: ReactNode;
  isQuiet?: boolean;
  row?: PageId;
}) {
  const { drag, editable } = useTable();
  const { attachLine, mark, dragged } = drag;
  const box = useRef<HTMLDivElement>(null);
  useEffect(
    () => (editable && box.current !== null ? attachLine(box.current, lineKey) : undefined),
    [editable, attachLine, lineKey],
  );
  return (
    <div
      ref={box}
      data-drop={mark?.key === lineKey ? mark.edge : undefined}
      data-dragged={(row !== undefined && dragged?.all.includes(row) === true) || undefined}
      role="row"
      // The header is the first row of the grid.
      aria-rowindex={index + 2}
      style={style}
      data-quiet={isQuiet === true ? true : undefined}
      className="db-row"
    >
      {children}
    </div>
  );
}

function RowLine({
  line,
  index,
  style,
  state,
}: LineProps & { line: Extract<Line, { is: "row" }> }) {
  const { columns } = useTable();
  return (
    <Frame index={index} style={style} lineKey={line.key} row={line.id}>
      {columns.map((column, at) => (
        <CellBox
          key={column.id}
          id={line.id}
          set={line.set}
          column={column}
          index={at}
          isActive={state.active === at}
          isMarked={state.marked !== null && at >= state.marked[0] && at <= state.marked[1]}
          editing={state.editing?.column === column.id ? state.editing : null}
        />
      ))}
    </Frame>
  );
}

/** What a group is, as its rows say it: an option, a person, a tick, or nothing. */
export function GroupLook({
  property,
  group,
}: {
  property: Property | undefined;
  group: RowsGroup;
}) {
  const option = property?.options?.find(({ id }) => id === group.group);
  if (option !== undefined) return <ValueView value={{ kind: "select", option }} />;
  const name = nameOfGroup(group, property);
  if (group.group === "none") return <span className="text-ink-muted">{name}</span>;
  if (property?.kind === "checkbox") {
    return (
      <span className="flex items-center gap-2">
        <TickMark ticked={group.group === "true"} />
        {name}
      </span>
    );
  }
  return (
    <span className="flex min-w-0 items-center gap-1.5">
      <Avatar name={name} size="xs" decorative />
      <bdi className="truncate">{name}</bdi>
    </span>
  );
}

function GroupLine({
  line,
  index,
  style,
  state,
}: LineProps & { line: Extract<Line, { is: "group" }> }) {
  const { groupedBy, columns, editable, onFold, onNew } = useTable();
  const { group, isFolded, set } = line;
  return (
    <Frame index={index} style={style} lineKey={line.key} isQuiet>
      <div
        role="gridcell"
        aria-colindex={1}
        aria-colspan={columns.length}
        aria-expanded={!isFolded}
        tabIndex={state.active === null ? -1 : 0}
        data-active={state.active !== null || undefined}
        data-whole
        className="db-cell db-pinned pl-1 font-medium"
      >
        <IconButton
          icon={ChevronRight}
          size="sm"
          tabIndex={-1}
          label={isFolded ? "Unfold the group" : "Fold the group"}
          onClick={() => onFold(set)}
          className={isFolded ? undefined : "rotate-90"}
        />
        <GroupLook property={groupedBy} group={group} />
        <span className="font-normal text-ink-faint tabular-nums">{group.count}</span>
        {editable && !isFolded && (
          <IconButton
            icon={Plus}
            size="sm"
            tabIndex={-1}
            label="New row in this group"
            onClick={() => onNew(set, "", "stay")}
            className="db-offer"
          />
        )}
      </div>
    </Frame>
  );
}

/** A row that is there and is still on its way. */
function MissingLine({ line, index, style, state }: LineProps & { line: Line }) {
  const { columns } = useTable();
  return (
    <Frame index={index} style={style} lineKey={line.key} isQuiet>
      <div
        role="gridcell"
        aria-colindex={1}
        aria-colspan={columns.length}
        aria-busy="true"
        tabIndex={state.active === null ? -1 : 0}
        data-active={state.active !== null || undefined}
        aria-label="This row is being loaded"
        data-whole
        className="db-cell"
      >
        <span className="h-1.5 w-40 rounded-full bg-sunken" />
      </div>
    </Frame>
  );
}

interface NewLineProps extends LineProps {
  set: GroupKey;
  /** Whether there is no row at all: then this line says what to do. */
  isFirst: boolean;
}

/** Where a new row is typed: its name, and Enter for the next one. */
function NewLine({ set, index, style, state, isFirst }: NewLineProps) {
  const { columns, onNew, onCell, onDone, desk, placeOf } = useTable();
  const place = { line: `${set}/new`, column: "title" } as const;
  // Its name is kept while it is typed, with all that the row gets beside it.
  const [id, setId] = useState(newId);
  const cell = () => desk.newCell(id, placeOf(set));
  const onSave = (title: string, onward: Onward) => {
    if (title === "") onDone(place, onward === "next" ? "stay" : onward);
    else onNew(set, title, onward);
  };
  const typed = useRef("");
  return (
    <Frame index={index} style={style} lineKey={place.line}>
      <div
        role="gridcell"
        aria-colindex={1}
        aria-colspan={columns.length}
        aria-label="New row: type its name"
        tabIndex={state.active === null ? -1 : 0}
        data-active={state.active !== null || undefined}
        onPointerUp={() => onCell(place, { extends: false })}
        style={{ width: columns[0]?.width }}
        data-whole
        className="db-cell db-pinned text-ink-faint"
      >
        <Icon icon={Plus} />
        <span className="truncate">
          {isFirst ? "Type a name to make the first row" : "New row"}
        </span>
        {state.editing !== null && (
          <TextEditor
            value={null}
            start={state.editing.start}
            label="Name of the new row"
            lines="one"
            read={readTitle}
            onTyped={(text) => {
              desk.writes.typing(cell(), text);
            }}
            onSave={(next) => {
              typed.current = next?.kind === "text" ? next.text : "";
              // It is on its way under a name of its own.
              desk.writes.typing(cell(), null);
            }}
            onWrong={(text, why) => {
              desk.writes.hold({ ...cell(), next: asWords(text) }, { is: "wrong", why });
              setId(newId());
            }}
            onGone={() => {
              desk.writes.leave(cell());
              setId(newId());
            }}
            onEnd={(onward) => {
              // It is made once. A field that is left without a word makes nothing.
              const title = typed.current;
              typed.current = "";
              onSave(title, onward);
            }}
          />
        )}
      </div>
    </Frame>
  );
}

export function LineOf({ line, isEmpty, ...props }: LineProps & { line: Line; isEmpty: boolean }) {
  switch (line.is) {
    case "group":
      return <GroupLine line={line} {...props} />;
    case "row":
      return <RowLine line={line} {...props} />;
    case "missing":
      return <MissingLine line={line} {...props} />;
    case "new":
      return <NewLine set={line.set} isFirst={isEmpty} {...props} />;
  }
}
