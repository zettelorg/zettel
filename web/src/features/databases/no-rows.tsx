import { Button } from "@/ui";

import { useShown } from "./context";
import { aboutIn, isWhole } from "./setup/tests";

/** Whether the rows are only some of those that there are. */
export function useIsFiltered(): boolean {
  const { database, view, own } = useShown();
  const { filters, filter_groups } = { ...view, ...own };
  const whole = filters.filter((test) => isWhole(test, aboutIn(database, test) ?? null));
  return whole.length + filter_groups.length > 0;
}

/** In the place of rows where there are none: why, and what leads to some. */
export function NoRows() {
  const { view, rows, setOwn, own, editable } = useShown();
  const isFiltered = useIsFiltered();
  const isEmpty = rows.sets.every(({ ids, tail }) => ids.length + tail.length === 0);
  // A calendar says it of its days, and has rows on others.
  if (rows.state.is !== "ready" || !isEmpty || rows.count > 0 || view.layout === "calendar") {
    return null;
  }
  if (!isFiltered) {
    return editable ? null : (
      <p className="py-6 text-center text-sm text-ink-muted">There are no rows yet.</p>
    );
  }
  const isOwn = own.filters !== undefined || own.filter_groups !== undefined;
  const { filters: _, filter_groups: __, fits: ___, ...rest } = own;
  return (
    <div className="flex flex-wrap items-center justify-center gap-3 py-6 text-sm text-ink-muted">
      <p>No row fits these filters.</p>
      <Button
        size="sm"
        onClick={() => setOwn(isOwn ? rest : { ...own, filters: [], filter_groups: [] })}
      >
        {isOwn ? "Reset" : "Show all rows"}
      </Button>
    </div>
  );
}
