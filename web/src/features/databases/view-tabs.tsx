import { Calendar, Columns3, Plus, Table2, type LucideIcon } from "lucide-react";
import { useEffect, useRef } from "react";

import { limits } from "@/api/limits";
import type { Database, NewColumn, Property, ViewId, ViewLayout } from "@/api/types";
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

/** A name for one more view, which none of them has. */
export const freeViewName = (name: string, { views }: Pick<Database, "views">): string =>
  freeName(
    name,
    views.map((view) => view.name),
  );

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
  const foundIn = ({ columns }: Database) =>
    columns.find(({ kind }) => isBoard && kind === "select") ?? columns.find(fits);
  const newIn = ({ columns }: Database): NewColumn => {
    const taken = columns.map(({ name }) => name);
    return isBoard
      ? { name: freeName("Status", taken), kind: "select", options: ["To do", "Doing", "Done"] }
      : { name: freeName("Date", taken), kind: "date" };
  };
  // Another press can have made one meanwhile.
  const made = foundIn(database) ?? (await setup.findColumn(foundIn, newIn));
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
    const { name } = layouts[layout];
    const made = await setup.addView((now) => sayNewView(freeViewName(name, now), wanted));
    if (made !== null) onMade(made.id);
  };
  const list = useRef<HTMLDivElement>(null);
  // Where there is no room for all of them, the one that is open is in sight.
  useEffect(() => {
    const box = list.current;
    if (box === null) return undefined;
    const show = () => {
      const tab = box.querySelector('[aria-selected="true"]')?.getBoundingClientRect();
      const room = box.getBoundingClientRect();
      if (tab === undefined) return;
      box.scrollLeft += Math.max(0, tab.right - room.right) - Math.max(0, room.left - tab.left);
    };
    const watch = new ResizeObserver(show);
    watch.observe(box);
    return () => watch.disconnect();
  }, []);
  return (
    <div className="flex min-w-0 items-center gap-1">
      <TabList ref={list} aria-label="Views">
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
