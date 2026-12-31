import {
  CalendarDays,
  Copy,
  Download,
  LayoutGrid,
  PencilLine,
  Rows3,
  Settings2,
  TableProperties,
  Trash2,
} from "lucide-react";
import { useState } from "react";

import { csvUrl } from "@/api/csv";
import { errorMessage } from "@/api/errors";
import { limits } from "@/api/limits";
import type { Property, ViewLayout } from "@/api/types";
import { sayCopy, sayDateProperty, sayGroupBy, sayLayout, sayLook } from "@/api/views";
import { useWorkspace } from "@/app/session";
import { freeName, kinds } from "@/features/properties";
import {
  AlertDialog,
  Button,
  Icon,
  Menu,
  MenuCheckboxItem,
  MenuItem,
  MenuSeparator,
  MenuSub,
} from "@/ui";

import { inOrder } from "../columns";
import { useShown } from "../context";
import { NameDialog } from "../dialogs";
import { canGroup } from "../table/column-menu";
import { layoutOf, layouts } from "../view-tabs";

/** Which columns the view shows. Each press shows or hides one. */
function Columns() {
  const { database, view, setup } = useShown();
  const toggle = ({ id }: Property, isShown: boolean) => {
    const hidden = isShown ? [...view.hidden, id] : view.hidden.filter((one) => one !== id);
    void setup.changeView(view, sayLook({ hidden }));
  };
  return (
    <MenuSub icon={TableProperties} label="Columns">
      {inOrder(database, view).map((property) => {
        const isShown = !view.hidden.includes(property.id);
        return (
          <MenuCheckboxItem
            key={property.id}
            checked={isShown}
            onCheckedChange={() => toggle(property, isShown)}
          >
            {property.name}
          </MenuCheckboxItem>
        );
      })}
      {database.columns.length === 0 && <MenuItem disabled>There is only the name</MenuItem>}
    </MenuSub>
  );
}

function Groups() {
  const { database, view, setup } = useShown();
  const offered = database.columns.filter(({ kind }) => canGroup(kind));
  if (offered.length === 0 || view.layout === "calendar") return null;
  return (
    <MenuSub icon={Rows3} label="Group by">
      {view.layout === "table" && (
        <MenuItem onClick={() => void setup.changeView(view, sayGroupBy(null))}>No groups</MenuItem>
      )}
      {offered.map(({ id, name, kind }) => (
        <MenuItem
          key={id}
          icon={kinds[kind].icon}
          onClick={() => void setup.changeView(view, sayGroupBy(id))}
        >
          {name}
          {view.group_by === id && <span className="sr-only"> (now)</span>}
        </MenuItem>
      ))}
    </MenuSub>
  );
}

function Dates() {
  const { database, view, setup } = useShown();
  const offered = database.columns.filter(({ kind }) => kind === "date");
  if (view.layout !== "calendar" || offered.length < 2) return null;
  return (
    <MenuSub icon={CalendarDays} label="Show by">
      {offered.map(({ id, name }) => (
        <MenuItem key={id} onClick={() => void setup.changeView(view, sayDateProperty(id))}>
          {name}
        </MenuItem>
      ))}
    </MenuSub>
  );
}

/** Everything about the view that is on the screen. Somebody who only reads can take its rows along as a file. */
export function ViewMenu() {
  const { database, view, own, setup, editable } = useShown();
  const { id: workspace } = useWorkspace();
  const [asked, setAsked] = useState<"rename" | "delete" | null>(null);
  const close = () => setAsked(null);
  const show = async (layout: ViewLayout) => {
    const wanted = await layoutOf(layout, database, setup);
    if (wanted !== null) void setup.changeView(view, sayLayout(wanted));
  };
  const names = database.views.map(({ name }) => name);
  return (
    <>
      <Menu
        align="end"
        trigger={
          <Button variant="ghost" iconStart={<Icon icon={Settings2} />}>
            View
          </Button>
        }
      >
        {editable && (
          <>
            <Columns />
            <Groups />
            <Dates />
            <MenuSub icon={LayoutGrid} label="Show as">
              {(["table", "board", "calendar"] as const).map((layout) => (
                <MenuItem
                  key={layout}
                  icon={layouts[layout].icon}
                  onClick={() => void show(layout)}
                >
                  {layouts[layout].name}
                </MenuItem>
              ))}
            </MenuSub>
            <MenuSeparator />
          </>
        )}
        <MenuItem
          icon={Download}
          render={
            <a href={csvUrl(workspace, database.id, view.id)} download="">
              Download as CSV
            </a>
          }
        >
          Download as CSV
        </MenuItem>
        {editable && (
          <>
            <MenuSeparator />
            <MenuItem icon={PencilLine} onClick={() => setAsked("rename")}>
              Rename view…
            </MenuItem>
            <MenuItem
              icon={Copy}
              onClick={() => void setup.addView(sayCopy(freeName(view.name, names), view, own))}
            >
              Duplicate view
            </MenuItem>
            {database.views.length > 1 && (
              <MenuItem icon={Trash2} tone="danger" onClick={() => setAsked("delete")}>
                Delete view…
              </MenuItem>
            )}
          </>
        )}
      </Menu>
      {asked === "rename" && (
        <NameDialog
          title={`Rename the view “${view.name}”`}
          label="Name of the view"
          name={view.name}
          max={limits.property_name_chars}
          onSave={(name) => setup.changeView(view, { name }, true)}
          onClose={close}
        />
      )}
      {asked === "delete" && (
        <AlertDialog
          open
          onOpenChange={(open) => {
            if (!open) close();
          }}
          title={`Delete the view “${view.name}”?`}
          description="It goes for everybody, with its filters and its order. No row is changed."
          confirmLabel="Delete"
          tone="danger"
          failureMessage={errorMessage}
          onConfirm={() => setup.deleteView(view.id).then(close)}
        />
      )}
    </>
  );
}
