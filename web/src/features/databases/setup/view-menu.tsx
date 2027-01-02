import {
  CalendarDays,
  Copy,
  Download,
  LayoutGrid,
  PencilLine,
  Plus,
  Rows3,
  Settings2,
  TableProperties,
  Trash2,
} from "lucide-react";
import { useState } from "react";

import { csvUrl } from "@/api/csv";
import { errorMessage } from "@/api/errors";
import { limits } from "@/api/limits";
import type { PropertyId, ViewLayout } from "@/api/types";
import { sayCopy, sayDateProperty, sayGroupBy, sayLayout } from "@/api/views";
import { useWorkspace } from "@/app/session";
import { kinds } from "@/features/properties";
import {
  AlertDialog,
  Button,
  Dialog,
  Icon,
  Menu,
  MenuCheckboxItem,
  MenuChoice,
  MenuGroup,
  MenuItem,
  MenuNote,
  MenuSeparator,
  MenuSub,
} from "@/ui";

import { inOrder, withHidden } from "../columns";
import { useShown } from "../context";
import { NameDialog } from "../dialogs";
import { canGroup } from "../table/column-menu";
import { freeViewName, layoutOf, layouts } from "../view-tabs";
import { ColumnChooser } from "./add-column";
import { wholeOf } from "./tests";

/** Which columns the view shows. Each press shows or hides one. */
function Columns({ onAdd }: { onAdd: () => void }) {
  const { database, view, asked, setup } = useShown();
  return (
    <MenuSub icon={TableProperties} label="Columns">
      {inOrder(database, view).map((property) => {
        const isShown = !asked.hidden.includes(property.id);
        return (
          <MenuCheckboxItem
            key={property.id}
            checked={isShown}
            onCheckedChange={() =>
              void setup.ask(view, (now) => ({ hidden: withHidden(now, property.id, isShown) }))
            }
          >
            {property.name}
          </MenuCheckboxItem>
        );
      })}
      {database.columns.length > 0 && <MenuSeparator />}
      <MenuItem icon={Plus} onClick={onAdd}>
        Add a column…
      </MenuItem>
    </MenuSub>
  );
}

const NONE = "none";

function Groups() {
  const { database, view, setup } = useShown();
  const offered = database.columns.filter(({ kind }) => canGroup(kind));
  if (offered.length === 0 || view.layout === "calendar") return null;
  const none = { value: NONE, label: "No groups" } as const;
  return (
    <MenuSub icon={Rows3} label="Group by">
      <MenuChoice<PropertyId | typeof NONE>
        value={view.group_by ?? NONE}
        options={[
          ...(view.layout === "table" ? [none] : []),
          ...offered.map(({ id, name, kind }) => ({
            value: id,
            label: name,
            icon: kinds[kind].icon,
          })),
        ]}
        onChoose={(id) => void setup.changeView(view, () => sayGroupBy(id === NONE ? null : id))}
      />
    </MenuSub>
  );
}

function Dates() {
  const { database, view, setup } = useShown();
  const offered = database.columns.filter(({ kind }) => kind === "date");
  if (view.layout !== "calendar" || view.date_property === null || offered.length < 2) return null;
  return (
    <MenuSub icon={CalendarDays} label="Show by">
      <MenuChoice
        value={view.date_property}
        options={offered.map(({ id, name }) => ({ value: id, label: name }))}
        onChoose={(id) => void setup.changeView(view, () => sayDateProperty(id))}
      />
    </MenuSub>
  );
}

/** Everything about the view that is on the screen. Somebody who only reads can take its rows along as a file. */
export function ViewMenu() {
  const { database, view, own, setup, editable } = useShown();
  const { id: workspace } = useWorkspace();
  const [asked, setAsked] = useState<"rename" | "delete" | "column" | null>(null);
  const close = () => setAsked(null);
  const show = async (layout: ViewLayout) => {
    const wanted = await layoutOf(layout, database, setup);
    if (wanted !== null) void setup.changeView(view, () => sayLayout(wanted));
  };
  // The file has what the view says, and its route takes nothing else.
  const isOwnSetup = Object.keys(own).length > 0;
  const download = isOwnSetup ? "Download the saved view as CSV" : "Download as CSV";
  return (
    <>
      <Menu
        align="end"
        trigger={
          <Button variant="ghost" title="View" iconStart={<Icon icon={Settings2} />}>
            <span className="db-word">View</span>
          </Button>
        }
      >
        {editable && (
          <MenuGroup label="For everybody">
            <Columns onAdd={() => setAsked("column")} />
            <Groups />
            <Dates />
            <MenuSub icon={LayoutGrid} label="Show as">
              <MenuChoice
                value={view.layout}
                options={(["table", "board", "calendar"] as const).map((layout) => ({
                  value: layout,
                  label: layouts[layout].name,
                  icon: layouts[layout].icon,
                }))}
                onChoose={(layout) => void show(layout)}
              />
            </MenuSub>
            <MenuItem icon={PencilLine} onClick={() => setAsked("rename")}>
              Rename view…
            </MenuItem>
            <MenuItem
              icon={Copy}
              onClick={() =>
                void setup.addView((now) =>
                  sayCopy(freeViewName(view.name, now), wholeOf(now, view), wholeOf(now, own)),
                )
              }
            >
              Duplicate view
            </MenuItem>
            {database.views.length > 1 && (
              <MenuItem icon={Trash2} tone="danger" onClick={() => setAsked("delete")}>
                Delete view…
              </MenuItem>
            )}
          </MenuGroup>
        )}
        {editable && <MenuSeparator />}
        <MenuItem
          icon={Download}
          render={
            <a href={csvUrl(workspace, database.id, view.id)} download="" aria-label={download} />
          }
        >
          {download}
        </MenuItem>
        {isOwnSetup && (
          <MenuNote>With the filters and the order that are saved, not with yours.</MenuNote>
        )}
      </Menu>
      {asked === "rename" && (
        <NameDialog
          title={`Rename the view “${view.name}”`}
          label="Name of the view"
          name={view.name}
          max={limits.property_name_chars}
          onSave={(name) => setup.changeView(view, () => ({ name }), true)}
          onClose={close}
        />
      )}
      {asked === "column" && (
        <Dialog
          open
          onOpenChange={(open) => {
            if (!open) close();
          }}
          size="sm"
          title="Add a column"
        >
          <ColumnChooser onDone={close} />
        </Dialog>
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
