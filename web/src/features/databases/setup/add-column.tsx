import { useQuery } from "@tanstack/react-query";
import { useState } from "react";

import { useWorkspace } from "@/app/session";
import { propertiesQuery, PropertyChooser } from "@/features/properties";

import { useShown } from "../context";
import { AddColumn } from "../table/header";

/** One more column: a new one, one that other pages have, or one that was deleted not long ago. */
export function AddColumnMenu() {
  const { database, setup } = useShown();
  const { id } = useWorkspace();
  const [isOpen, setOpen] = useState(false);
  const all = useQuery({ ...propertiesQuery(id), enabled: isOpen }).data ?? [];
  const has = new Set(database.columns.map((column) => column.id));
  return (
    <AddColumn open={isOpen} onOpenChange={setOpen}>
      <PropertyChooser
        offered={all.filter((property) => !has.has(property.id))}
        offeredAs="Of the workspace"
        deleted={database.deleted}
        taken={database.columns.map(({ name }) => name)}
        mayMake
        onPick={(property) => {
          setOpen(false);
          void setup.addColumn({ property: property.id });
        }}
        onRestore={(property) => {
          setOpen(false);
          void setup.restoreColumn(property.id);
        }}
        onMake={(wanted) => {
          setOpen(false);
          void setup.addColumn(wanted);
        }}
      />
    </AddColumn>
  );
}
