import { atLeastLevel } from "@/features/sharing";
import { TITLE } from "@/features/properties";

import type { Column } from "../columns";
import { useShown } from "../context";
import { AddColumnMenu } from "../setup/add-column";
import { ColumnMenu } from "./column-menu";
import { type Cell, HEADER } from "./cursor";
import { HeaderCell } from "./header";
import type { useColumnEvents } from "./use-column-events";
import type { DrawnColumn } from "./use-lines";

interface HeaderRowProps {
  columns: readonly DrawnColumn[];
  height: number;
  at: Cell | null;
  onReach: (cell: Cell) => void;
  events: ReturnType<typeof useColumnEvents>;
  pull: (column: { id: string; width: number } | null) => void;
}

/** The names of the columns, which stay above the rows. */
export function HeaderRow({ columns, height, at, onReach, events, pull }: HeaderRowProps) {
  const { database, view, own, editable } = useShown();
  const sorts = own.sorts ?? view.sorts;
  const isAt = ({ id }: Column) => at?.line === HEADER && at.column === id;
  return (
    <div
      role="row"
      aria-rowindex={1}
      style={{ height }}
      className="db-names sticky top-0 flex border-b border-line bg-canvas text-sm text-ink-muted"
    >
      {columns.map((column, index) => (
        <HeaderCell
          key={column.id}
          column={column}
          index={index}
          isActive={isAt(column)}
          sort={sorts.find(({ property, field }) =>
            column.id === TITLE ? field === "title" : property === column.id,
          )}
          width={column.width}
          wide={column.wide}
          mayMove={editable}
          menu={
            <ColumnMenu
              property={column.property}
              editable={editable}
              mayDelete={atLeastLevel(database.level, "full")}
              on={events.eventsOf(column)}
            />
          }
          onWidth={(width, isDone) => {
            // Whoever may not change the view has it wider as long as they look at it.
            pull(isDone && editable ? null : { id: column.id, width });
            if (isDone && editable) events.resize(column.id, width);
          }}
          onDrop={events.reorder}
          onReach={() => onReach({ line: HEADER, column: column.id })}
        />
      ))}
      {/* It is a column as well: the one that is not there yet. */}
      {editable && (
        <div role="columnheader" aria-colindex={columns.length + 1}>
          <AddColumnMenu />
        </div>
      )}
    </div>
  );
}
