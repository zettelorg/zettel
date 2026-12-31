import { Calendar, Columns3, Plus, Table2, type LucideIcon } from "lucide-react";

import { limits } from "@/api/limits";
import type { Database, Property, ViewId, ViewLayout } from "@/api/types";
import { sayNewView, type NewLayout } from "@/api/views";
import { freeName } from "@/features/properties";
import { Icon, IconButton, Menu, MenuItem, Tab, TabList } from "@/ui";

import { canGroup } from "./table/column-menu";
import type { Setup } from "./use-setup";

export const layouts: Record<ViewLayout, { name: string; icon: LucideIcon }> = {
  table: { name: "Table", icon: Table2 },
  board: { name: "Board", icon: Columns3 },
  calendar: { name: "Calendar", icon: Calendar },
};

/**
 * What a board or a calendar needs: the column that it goes by. If the database has none, one is made, because somebody who
 * wants a calendar wants days in it.
 */
export async function layoutOf(
  layout: ViewLayout,
  database: Database,
  setup: Setup,
): Promise<NewLayout | null> {
  if (layout === "table") return { layout };
  const isBoard = layout === "board";
  const fits = ({ kind }: Property) => (isBoard ? canGroup(kind) : kind === "date");
  const [select] = database.columns.filter(({ kind }) => isBoard && kind === "select");
  const found = select ?? database.columns.find(fits);
  const taken = database.columns.map(({ name }) => name);
  const made =
    found ??
    (await setup.addColumn(
      isBoard
        ? { name: freeName("Status", taken), kind: "select", options: ["To do", "Doing", "Done"] }
        : { name: freeName("Date", taken), kind: "date" },
    ));
  if (made === null) return null;
  return isBoard ? { layout, group_by: made.id } : { layout, date_property: made.id };
}

export interface ViewTabsProps {
  database: Database;
  setup: Setup;
  editable: boolean;
  onMade: (view: ViewId) => void;
}

/** The views of a database, as tabs, and the way to one more. */
export function ViewTabs({ database, setup, editable, onMade }: ViewTabsProps) {
  const add = async (layout: ViewLayout) => {
    const wanted = await layoutOf(layout, database, setup);
    if (wanted === null) return;
    const name = freeName(
      layouts[layout].name,
      database.views.map((view) => view.name),
    );
    const made = await setup.addView(sayNewView(name, wanted));
    if (made !== null) onMade(made.id);
  };
  return (
    <div className="flex min-w-0 items-center gap-1">
      <TabList aria-label="Views">
        {database.views.map(({ id, name, layout }) => (
          <Tab key={id} value={id}>
            <Icon icon={layouts[layout].icon} size="sm" />
            <bdi>{name}</bdi>
          </Tab>
        ))}
      </TabList>
      {editable && database.views.length < limits.database_views && (
        <Menu trigger={<IconButton icon={Plus} size="sm" label="Add a view" />}>
          {(["table", "board", "calendar"] as const).map((layout) => (
            <MenuItem key={layout} icon={layouts[layout].icon} onClick={() => void add(layout)}>
              {layouts[layout].name}
            </MenuItem>
          ))}
        </Menu>
      )}
    </div>
  );
}
