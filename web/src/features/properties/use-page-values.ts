import { type QueryClient, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useMemo, useState, useSyncExternalStore } from "react";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { PageId, PageProperty, WorkspaceId } from "@/api/types";
import { sayCells } from "@/api/values";
import { useWorkspace } from "@/app/session";

import { cellOf, type Change, type ColumnId, TITLE } from "./change";
import { Living } from "./living";
import { pagePropertiesQuery, propertiesQuery } from "./queries";
import { ValueWrites } from "./writes";

const PROPERTIES = "/api/workspaces/{workspace_id}/pages/{page_id}/properties";

const named = (column: ColumnId) => {
  if (column === TITLE) throw new Error("The title has a field of its own.");
  return column;
};

/** The values of one page, as they stand under its title. */
class PageValues {
  readonly writes: ValueWrites;

  constructor(client: QueryClient, workspace_id: WorkspaceId, page: PageId) {
    const query = pagePropertiesQuery(workspace_id, page);
    const path = { workspace_id, page_id: page };
    this.writes = new ValueWrites(`page.${page}`, page, {
      send: async (changes) => {
        const body = sayCells(
          changes.map((change) => ({ ...change, property: named(change.column) })),
        );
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
      look: async ({ column }) => {
        const now = await client.query({ ...query, staleTime: 0 });
        return now.find(({ id }) => id === column)?.value ?? null;
      },
    });
  }
}

const living = new Living<PageValues>();

/** What a page has of its properties, with what the person has just written, and the way to write. */
export function usePageValues(page: PageId) {
  const { id: workspace } = useWorkspace();
  const client = useQueryClient();
  const asked = useQuery(pagePropertiesQuery(workspace, page));
  const [values] = useState(() =>
    living.of(`${workspace}:${page}`, () => new PageValues(client, workspace, page)),
  );
  const { writes } = values;
  const { pending, unsaved } = useSyncExternalStore(writes.subscribe, writes.view);
  const isHere = asked.data !== undefined;
  // A property that was only just chosen has no value yet, and the server does not count it to the page.
  const isElsewhere = ({ change }: { change: Change }) =>
    asked.data?.every(({ id }) => id !== change.column) === true;
  const others = useQuery({
    ...propertiesQuery(workspace),
    enabled: unsaved.some(isElsewhere),
  }).data;
  useEffect(() => {
    if (isHere) void writes.restore();
  }, [writes, isHere]);
  const items = useMemo(
    () =>
      asked.data?.map((property) => {
        const value = pending.get(cellOf(page, property.id));
        return value === undefined ? property : { ...property, value };
      }),
    [asked.data, pending, page],
  );
  return { asked, items, writes, unsaved, others: others ?? [] };
}
