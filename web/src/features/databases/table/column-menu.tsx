import {
  ArrowDown,
  ArrowLeft,
  ArrowRight,
  ArrowUp,
  EyeOff,
  ListFilter,
  MoveHorizontal,
  PencilLine,
  Rows3,
  SlidersHorizontal,
  Trash2,
} from "lucide-react";

import type { Direction, Property, PropertyKind } from "@/api/types";
import { hasOptions } from "@/features/properties";
import { MenuItem, MenuSeparator, MenuSub } from "@/ui";

/** The kinds that rows can be ordered by. The others have no order that people agree on. */
export const canSort: Record<PropertyKind, boolean> = {
  text: true,
  number: true,
  checkbox: true,
  date: true,
  select: true,
  multi_select: false,
  tags: false,
  person: false,
  relation: false,
  url: true,
};

/** The kinds that rows can be put in groups by. */
export const canGroup = (kind: PropertyKind): boolean =>
  kind === "select" || kind === "person" || kind === "checkbox";

const orders: Record<PropertyKind, readonly [string, string]> = {
  text: ["Sort A to Z", "Sort Z to A"],
  url: ["Sort A to Z", "Sort Z to A"],
  number: ["Smallest first", "Largest first"],
  date: ["Earliest first", "Latest first"],
  checkbox: ["Unticked first", "Ticked first"],
  select: ["First option first", "Last option first"],
  multi_select: ["", ""],
  tags: ["", ""],
  person: ["", ""],
  relation: ["", ""],
};

/** What somebody can ask of a column. */
export interface ColumnEvents {
  sort: (direction: Direction) => void;
  filter: () => void;
  groupBy: () => void;
  rename: () => void;
  options: () => void;
  move: (by: 1 | -1) => void;
  width: (by: 1 | -1 | null) => void;
  hide: () => void;
  remove: () => void;
}

export interface ColumnMenuProps {
  /** `null`: the names of the rows. */
  property: Property | null;
  editable: boolean;
  /** Whether the reader may delete a column with all its values. */
  mayDelete: boolean;
  on: ColumnEvents;
}

type PartProps = Omit<ColumnMenuProps, "property"> & { property: Property };

/** What a property is called, and what there is to choose. The tags are changed on a screen of their own. */
function Naming({ property, on }: PartProps) {
  if (property.kind === "tags") return null;
  return (
    <>
      <MenuItem icon={PencilLine} onClick={on.rename}>
        Rename…
      </MenuItem>
      {hasOptions(property.kind) && (
        <MenuItem icon={SlidersHorizontal} onClick={on.options}>
          Edit options…
        </MenuItem>
      )}
      <MenuSeparator />
    </>
  );
}

function Moving({ on }: Pick<ColumnMenuProps, "on">) {
  return (
    <>
      <MenuItem icon={ArrowLeft} onClick={() => on.move(-1)}>
        Move left
      </MenuItem>
      <MenuItem icon={ArrowRight} onClick={() => on.move(1)}>
        Move right
      </MenuItem>
    </>
  );
}

function Leaving({ property, mayDelete, on }: PartProps) {
  const isOwn = property.home === "database";
  return (
    <>
      <MenuItem icon={EyeOff} onClick={on.hide}>
        Hide in this view
      </MenuItem>
      {(mayDelete || !isOwn) && (
        <MenuItem icon={Trash2} tone="danger" onClick={on.remove}>
          {isOwn ? "Delete…" : "Take out of this database…"}
        </MenuItem>
      )}
    </>
  );
}

function Sorting({ kind, on }: Pick<ColumnMenuProps, "on"> & { kind: PropertyKind }) {
  const [up, down] = orders[kind];
  return (
    <>
      <MenuItem icon={ArrowUp} onClick={() => on.sort("ascending")}>
        {up}
      </MenuItem>
      <MenuItem icon={ArrowDown} onClick={() => on.sort("descending")}>
        {down}
      </MenuItem>
    </>
  );
}

/** What can be done with a column. Somebody who only reads can sort and filter, for themselves. */
export function ColumnMenu(props: ColumnMenuProps) {
  const { property, editable, on } = props;
  const kind = property?.kind ?? "text";
  // The names of the rows are always there, and always first.
  const own = editable && property !== null ? { ...props, property } : null;
  return (
    <>
      {own !== null && <Naming {...own} />}
      {canSort[kind] && <Sorting kind={kind} on={on} />}
      <MenuItem icon={ListFilter} onClick={on.filter}>
        Filter…
      </MenuItem>
      {own !== null && canGroup(kind) && (
        <MenuItem icon={Rows3} onClick={on.groupBy}>
          Group by this
        </MenuItem>
      )}
      {editable && <MenuSeparator />}
      {own !== null && <Moving on={on} />}
      {editable && (
        <MenuSub icon={MoveHorizontal} label="Width">
          <MenuItem closeOnClick={false} onClick={() => on.width(1)}>
            Wider
          </MenuItem>
          <MenuItem closeOnClick={false} onClick={() => on.width(-1)}>
            Narrower
          </MenuItem>
          <MenuItem onClick={() => on.width(null)}>As usual</MenuItem>
        </MenuSub>
      )}
      {own !== null && <Leaving {...own} />}
    </>
  );
}
