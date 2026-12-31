import { X } from "lucide-react";

import { limits } from "@/api/limits";
import type { OwnSetup } from "@/api/rows";
import type { Direction, RowSort } from "@/api/types";
import { IconButton, Select } from "@/ui";

import { useShown } from "../context";
import { canSort } from "../table/column-menu";
import { ColumnChoice } from "./filters";
import { aboutIn } from "./tests";

export interface SortsProps {
  sorts: readonly RowSort[];
  onChange: (own: OwnSetup) => void;
}

/** What the rows are ordered by, the most important first. Without it they are in the order that people give them. */
export function Sorts({ sorts, onChange }: SortsProps) {
  const { database } = useShown();
  const used = sorts.map((sort) => aboutIn(database, sort));
  const free = [null, ...database.columns.filter(({ kind }) => canSort[kind])].filter(
    (property) => !used.includes(property),
  );
  const replace = (at: number, sort: RowSort | null) =>
    onChange({
      sorts: sorts.flatMap((one, index) => (index !== at ? [one] : sort === null ? [] : [sort])),
    });
  return (
    <div className="grid gap-2.5">
      {sorts.length === 0 && (
        <p className="text-sm text-ink-muted">
          The rows are in the order that people gave them by hand.
        </p>
      )}
      <ol className="grid gap-2">
        {sorts.map((sort, at) => {
          const property = used[at];
          const name = property === undefined ? "Something else" : (property?.name ?? "Name");
          return (
            <li key={sort.property ?? sort.field} className="db-sort">
              <bdi className="truncate">{name}</bdi>
              <Select<Direction>
                label={`Direction of ${name}`}
                hideLabel
                value={sort.direction}
                options={[
                  { value: "ascending", label: "Ascending" },
                  { value: "descending", label: "Descending" },
                ]}
                onValueChange={(direction) => replace(at, { ...sort, direction })}
              />
              <IconButton
                icon={X}
                label={`No longer sort by ${name}`}
                onClick={() => replace(at, null)}
              />
            </li>
          );
        })}
      </ol>
      {sorts.length < limits.view_sorts && (
        <div>
          <ColumnChoice
            label={sorts.length === 0 ? "Sort by…" : "Then by…"}
            columns={free}
            onPick={(property) =>
              onChange({
                sorts: [
                  ...sorts,
                  {
                    ...(property === null ? { field: "title" } : { property: property.id }),
                    direction: "ascending",
                  },
                ],
              })
            }
          />
        </div>
      )}
    </div>
  );
}
