import { useQuery } from "@tanstack/react-query";
import { useState } from "react";

import { useWorkspace } from "@/app/session";
import { propertiesQuery, PropertyChooser } from "@/features/properties";

import { useShown } from "../context";
import { AddColumn } from "../table/header";

/** One more column: a new one, one that other pages have, or one that was deleted not long ago. */
export function ColumnChooser({ onDone }: { onDone: () => void }) {
  const { database, setup } = useShown();
  const { id } = useWorkspace();
  const all = useQuery(propertiesQuery(id)).data ?? [];
  const has = new Set(database.columns.map((column) => column.id));
  return (
    <PropertyChooser
      offered={all.filter((property) => !has.has(property.id))}
      offeredAs="Of the workspace"
      deleted={database.deleted}
      taken={database.columns.map(({ name }) => name)}
      mayMake
      onPick={(property) => {
        onDone();
        void setup.addColumn({ property: property.id });
      }}
      onRestore={(property) => {
        onDone();
        void setup.restoreColumn(property.id);
      }}
      onMake={(wanted) => {
        onDone();
        void setup.addColumn(wanted);
      }}
    />
  );
}

/** The same behind the last column of a table. */
export function AddColumnMenu() {
  const [isOpen, setOpen] = useState(false);
  return (
    <AddColumn open={isOpen} onOpenChange={setOpen}>
      {isOpen && <ColumnChooser onDone={() => setOpen(false)} />}
    </AddColumn>
  );
}
