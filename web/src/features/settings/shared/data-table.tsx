import type { ReactNode } from "react";

import { cx, Skeleton } from "@/ui";

export type ColumnShow = "always" | "wide";

export interface Column<Row> {
  id: string;
  header: string;
  cell: (row: Row) => ReactNode;
  /** `wide` leaves the column out where there is little room. The first column always shows. */
  show?: ColumnShow;
}

export interface TableShape<Row> {
  /** Names the table for screen readers: "Members of Family". */
  caption: string;
  /** The first column says what the row is, and takes the room the others leave. */
  columns: readonly Column<Row>[];
  /** What can be done with a row, in a last column of its own: a button or a `RowMenu`. */
  actions?: ((row: Row) => ReactNode) | undefined;
}

export interface DataTableProps<Row> extends TableShape<Row> {
  rows: readonly Row[];
  rowKey: (row: Row) => string;
}

const shows: Record<ColumnShow, string> = {
  always: "",
  wide: "hidden @2xl:table-cell",
};

function place<Row>({ show = "always" }: Column<Row>, first: boolean): string {
  // The trick that lets a table cell shrink: no width of its own, and all that is left over.
  return cx("px-2.5 text-left", first ? "w-full max-w-0" : cx("whitespace-nowrap", shows[show]));
}

function Head<Row>({ columns, actions }: Pick<TableShape<Row>, "columns" | "actions">) {
  return (
    <thead>
      <tr className="border-b border-line text-xs text-ink-muted">
        {columns.map((column, index) => (
          <th
            key={column.id}
            scope="col"
            className={cx("h-row font-medium", place(column, index === 0))}
          >
            {column.header}
          </th>
        ))}
        {actions !== undefined && (
          <th scope="col" className="px-1">
            <span className="sr-only">Actions</span>
          </th>
        )}
      </tr>
    </thead>
  );
}

// Pulled out by the padding of a cell, so that the text of the first column starts where the
// page's does, and the lines between rows reach a little further than the text.
const table = "-mx-2.5 w-[calc(100%+1.25rem)] border-collapse text-sm";
const bodyRow = "border-b border-line";
const bodyCell = "h-13 py-2 align-middle";

/** A plain table. Its first column is the row's header, and gives way when room is short. */
export function DataTable<Row>({ caption, columns, rows, rowKey, actions }: DataTableProps<Row>) {
  return (
    <table className={table}>
      <caption className="sr-only">{caption}</caption>
      <Head columns={columns} actions={actions} />
      <tbody>
        {rows.map((row) => (
          <tr key={rowKey(row)} className={bodyRow}>
            {columns.map((column, index) =>
              index === 0 ? (
                <th
                  key={column.id}
                  scope="row"
                  className={cx(bodyCell, "font-normal", place(column, true))}
                >
                  {column.cell(row)}
                </th>
              ) : (
                <td key={column.id} className={cx(bodyCell, place(column, false))}>
                  {column.cell(row)}
                </td>
              ),
            )}
            {actions !== undefined && (
              <td className={cx(bodyCell, "px-1 text-right whitespace-nowrap")}>{actions(row)}</td>
            )}
          </tr>
        ))}
      </tbody>
    </table>
  );
}

const placeholders = ["w-40", "w-56", "w-32"] as const;

/** The table while its rows are on their way: the same head, so nothing jumps when they arrive. */
export function TableSkeleton<Row>({ caption, columns, actions }: TableShape<Row>) {
  return (
    <table className={table} aria-busy="true">
      <caption className="sr-only">{caption}, loading</caption>
      <Head columns={columns} actions={actions} />
      <tbody>
        {placeholders.map((width) => (
          <tr key={width} className={bodyRow}>
            <td colSpan={columns.length + (actions === undefined ? 0 : 1)} className={bodyCell}>
              <Skeleton className={cx("mx-2.5 max-w-full", width)} />
            </td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}
