import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { PageId, PageProperty, Property, PropertyValue } from "@/api/types";
import { sayAnyway, sayCells } from "@/api/values";
import { useWorkspace } from "@/app/session";

import { plainText } from "./format";
import { pagePropertiesQuery } from "./queries";
import { leftIn } from "./left";
import { cellOf, type Change, TITLE, ValueWrites } from "./writes";

const PROPERTIES = "/api/workspaces/{workspace_id}/pages/{page_id}/properties";

/** What a page has of its properties, with what the person has just written, and the way to write. */
export function usePageValues(page: PageId) {
  const { id: workspace_id } = useWorkspace();
  const client = useQueryClient();
  const asked = useQuery(pagePropertiesQuery(workspace_id, page));
  const [writes] = useState(() => {
    const query = pagePropertiesQuery(workspace_id, page);
    const path = { workspace_id, page_id: page };
    return new ValueWrites(page, {
      send: async ({ column, kind, base, next }, how) => {
        if (column === TITLE) throw new Error("The title has a field of its own.");
        const say = how === "careful" ? sayCells : sayAnyway;
        const body = say([{ property: column, kind, base, next }]);
        const { values } = await request(`PATCH ${PROPERTIES}`, { path, body });
        // An answer that is on its way was made before this change.
        await client.cancelQueries({ queryKey: query.queryKey });
        client.setQueryData(query.queryKey, (now: PageProperty[] | undefined) =>
          now?.map((property) => {
            const said = values.find(({ property_id }) => property_id === property.id);
            return said === undefined ? property : { ...property, value: said.value };
          }),
        );
        void client.invalidateQueries({ queryKey: keys.properties(workspace_id) });
      },
      look: async (_page, column) => {
        const now = await client.query({ ...query, staleTime: 0 });
        return now.find(({ id }) => id === column)?.value ?? null;
      },
    });
  });
  const view = useSyncExternalStore(writes.subscribe, writes.view);
  const items = useMemo(
    () =>
      asked.data?.map((property) => {
        const pending = view.pending.get(cellOf(page, property.id));
        return pending === undefined ? property : { ...property, value: pending };
      }),
    [asked.data, view.pending, page],
  );
  return { asked, items, writes, unsaved: view.unsaved };
}

/**
 * Shows what was typed on this screen before it was left, and never stored. `find` says of a cell which property it is of and
 * what is in it now, or `null` for one that is no longer there.
 */
export function useLeftBehind(
  writes: ValueWrites,
  isKnown: boolean,
  find: (cell: string) => {
    of: Pick<Change, "page" | "column">;
    property: Property;
    value: PropertyValue | null;
  } | null,
): void {
  const isDone = useRef(false);
  useEffect(() => {
    if (isDone.current || !isKnown) return;
    isDone.current = true;
    for (const { cell, typed } of writes.leftBehind()) {
      const found = find(cell);
      if (found === null || plainText(found.value) === typed) {
        writes.typing(cell, null);
        continue;
      }
      const { of, property, value: base } = found;
      writes.hold(...leftIn({ columns: [property] }, { ...of, base }, typed));
    }
  }, [isKnown, find, writes]);
}
