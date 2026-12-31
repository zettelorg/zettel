import { useState, type ReactNode } from "react";

import { limits } from "@/api/limits";
import type { Property, PropertyId } from "@/api/types";
import { sayGroupBy, sayLook } from "@/api/views";
import { errorMessage } from "@/api/errors";
import { type ColumnId, TITLE } from "@/features/properties";
import { AlertDialog } from "@/ui";

import { type Column, inOrder, movedColumn, withWidth } from "../columns";
import { useShown } from "../context";
import { NameDialog } from "../dialogs";
import { OptionsDialog } from "../setup/options-dialog";
import type { ColumnEvents } from "./column-menu";

/** How much wider or narrower a column gets in one step of its menu. */
const STEP = 40;

type Asked =
  | { is: "rename"; property: Property }
  | { is: "options"; property: PropertyId }
  | { is: "remove"; property: Property };

/** What the menus of the columns do, and the dialogs that they open. */
export function useColumnEvents(columns: readonly Column[], onBack: () => void) {
  const { database, view, setup, own, setOwn, onFilter } = useShown();
  const [asked, setAsked] = useState<Asked | null>(null);
  const close = () => setAsked(null);

  const reorder = (id: PropertyId, before: PropertyId | null) => {
    const order = movedColumn(
      inOrder(database, view).map((property) => property.id),
      id,
      before,
    );
    void setup.look(view, sayLook({ order }), { column_order: order });
  };
  const resize = (id: ColumnId, width: number | null) => {
    const others = view.widths.filter(({ property, field }) =>
      id === TITLE ? field !== "title" : property !== id,
    );
    const widths = width === null ? others : withWidth(view, id, width);
    void setup.look(view, sayLook({ widths }), { widths });
  };
  /** The column that this one goes before when it moves one place. Only those that are shown count. */
  const beside = (id: PropertyId, by: 1 | -1): PropertyId | null => {
    const shown = columns.flatMap((column) => (column.id === TITLE ? [] : [column.id]));
    return shown[shown.indexOf(id) + (by === 1 ? 2 : -1)] ?? null;
  };
  const eventsOf = ({ id, property, width }: Column): ColumnEvents => ({
    sort: (direction) =>
      setOwn({
        ...own,
        sorts: [id === TITLE ? { field: "title", direction } : { property: id, direction }],
      }),
    filter: () => onFilter(id),
    groupBy: () => void setup.changeView(view, sayGroupBy(id === TITLE ? null : id)),
    rename: () => property !== null && setAsked({ is: "rename", property }),
    options: () => property !== null && setAsked({ is: "options", property: property.id }),
    move: (by) => {
      if (id === TITLE || (by === -1 && columns[1]?.id === id)) return;
      reorder(id, beside(id, by));
    },
    width: (by) => resize(id, by === null ? null : width + by * STEP),
    hide: () => {
      if (id === TITLE) return;
      void setup.changeView(view, sayLook({ hidden: [...view.hidden, id] }));
    },
    remove: () => property !== null && setAsked({ is: "remove", property }),
  });

  const dialogs = (): ReactNode => {
    switch (asked?.is) {
      case undefined:
        return null;
      case "rename": {
        const { id, name } = asked.property;
        return (
          <NameDialog
            title={`Rename “${name}”`}
            label="Name of the column"
            name={name}
            max={limits.property_name_chars}
            onSave={(wanted) => setup.changeProperty(id, { name: wanted, expected_name: name })}
            onClose={close}
          />
        );
      }
      case "options": {
        const property = database.columns.find(({ id }) => id === asked.property);
        return property === undefined ? null : (
          <OptionsDialog property={property} level={database.level} onClose={close} />
        );
      }
      case "remove": {
        const { name, home } = asked.property;
        const isOwn = home === "database";
        return (
          <AlertDialog
            open
            onOpenChange={(open) => {
              if (!open) close();
            }}
            title={isOwn ? `Delete “${name}”?` : `Take “${name}” out of this database?`}
            description={
              isOwn
                ? "Every row loses its value there. For 30 days you can bring the column back, with all its values, where columns are added."
                : "The pages keep their values. The column can be added again."
            }
            confirmLabel={isOwn ? "Delete" : "Take out"}
            tone="danger"
            failureMessage={errorMessage}
            onConfirm={async () => {
              await setup.removeColumn(asked.property);
              close();
              // The header is gone that this was asked from: its neighbour has the keyboard now.
              requestAnimationFrame(() => requestAnimationFrame(onBack));
            }}
          />
        );
      }
    }
  };
  return { eventsOf, reorder, resize, dialogs: dialogs() };
}
