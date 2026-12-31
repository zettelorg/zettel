import { type QueryClient, useQueryClient } from "@tanstack/react-query";
import { useMemo } from "react";

import { behaviourOf, errorMessage } from "@/api/errors";
import { keys } from "@/api/keys";
import { LOOK_FIRST, UNKNOWN, wasRefused } from "@/api/outcome";
import { request } from "@/api/request";
import type {
  ChangeProperty,
  ChangeView,
  Database,
  NewColumn,
  NewView,
  PageId,
  Property,
  PropertyId,
  View,
  ViewId,
  WorkspaceId,
} from "@/api/types";
import { useWorkspace } from "@/app/session";
import { showToast } from "@/ui";

import { databaseQuery } from "./queries";

const W = "/api/workspaces/{workspace_id}";
const D = `${W}/databases/{page_id}`;

interface Send<Answer> {
  /** What did not happen, if it did not: "The column was not renamed." */
  notDone: string;
  send: () => Promise<Answer>;
  /** What is shown before the answer is there, for what is harmless to show too early. */
  early?: (now: Database) => Database;
  /** Who made the change says its failure itself. */
  isSaid?: boolean;
}

/** One view of a database with some of it changed. */
export const withView = (database: Database, id: ViewId, change: Partial<View>): Database => ({
  ...database,
  views: database.views.map((view) => (view.id === id ? { ...view, ...change } : view)),
});

/** Says that a change was not made, or that nobody knows. A session that has ended is said by the sign-in dialog. */
function sayFailure(notDone: string, error: unknown): void {
  if (behaviourOf(error) === "sign_in") return;
  showToast({
    ...(wasRefused(error)
      ? { title: `${notDone} ${errorMessage(error)}` }
      : { title: UNKNOWN, description: LOOK_FIRST }),
    tone: "danger",
  });
}

/** Sends the changes of one database, and has it asked for again after each of them. */
function sender(client: QueryClient, workspace: WorkspaceId, database: PageId) {
  const { queryKey } = databaseQuery(workspace, database);
  const show = async (early: (now: Database) => Database) => {
    await client.cancelQueries({ queryKey, exact: true });
    client.setQueryData(queryKey, (now: Database | undefined) => now && early(now));
  };
  return async <Answer>({ notDone, send, early, isSaid }: Send<Answer>): Promise<Answer | null> => {
    if (early !== undefined) await show(early);
    try {
      const answer = await send();
      await client.invalidateQueries({ queryKey: keys.properties(workspace) });
      return answer;
    } catch (error) {
      void client.invalidateQueries({ queryKey, exact: true });
      if (isSaid === true) throw error;
      sayFailure(notDone, error);
      return null;
    }
  };
}

/**
 * The changes to what a database is made of: its columns and its views. They are for everybody who can open it. Each settles
 * when the database has been asked for again, and a failure is said.
 */
export function useSetup({ id: page_id }: Pick<Database, "id">) {
  const { id: workspace_id } = useWorkspace();
  const client = useQueryClient();
  return useMemo(() => {
    const path = { workspace_id, page_id };
    const run = sender(client, workspace_id, page_id);
    const patchView = (view_id: ViewId, body: ChangeView) =>
      request(`PATCH ${D}/views/{view_id}`, { path: { ...path, view_id }, body });
    const property = (property_id: PropertyId) => ({ workspace_id, property_id });
    return {
      /** Changes a view, and shows it at once: for what says nothing about which rows there are. */
      look: (view: View, body: ChangeView, early: Partial<View>) =>
        run({
          notDone: "The view was not changed.",
          send: () => patchView(view.id, body),
          early: (now) => withView(now, view.id, early),
        }),
      changeView: (view: View, body: ChangeView, isSaid = false) =>
        run({ notDone: "The view was not changed.", send: () => patchView(view.id, body), isSaid }),
      addView: (body: NewView) =>
        run({
          notDone: "The view was not made.",
          send: () => request(`POST ${D}/views`, { path, body }),
        }),
      deleteView: (view_id: ViewId) =>
        run({
          notDone: "The view was not deleted.",
          send: () => request(`DELETE ${D}/views/{view_id}`, { path: { ...path, view_id } }),
          isSaid: true,
        }),
      addColumn: (body: NewColumn) =>
        run({
          notDone: "The column was not made.",
          send: () => request(`POST ${D}/columns`, { path, body }),
        }),
      changeProperty: (id: PropertyId, body: ChangeProperty) =>
        run({
          notDone: "The column was not changed.",
          send: () => request(`PATCH ${W}/properties/{property_id}`, { path: property(id), body }),
          isSaid: true,
        }),
      /** Deletes a column with all its values, or takes one of the workspace out of this database. */
      removeColumn: ({ id, home }: Property) =>
        run<unknown>({
          notDone: "The column was not removed.",
          send: () =>
            home === "database"
              ? request(`DELETE ${W}/properties/{property_id}`, { path: property(id) })
              : request(`DELETE ${D}/columns/{property_id}`, {
                  path: { ...path, property_id: id },
                }),
          isSaid: true,
        }),
      restoreColumn: (id: PropertyId) =>
        run({
          notDone: "The column was not brought back.",
          send: () => request(`POST ${W}/properties/{property_id}/restore`, { path: property(id) }),
        }),
      run,
    };
  }, [client, workspace_id, page_id]);
}

export type Setup = ReturnType<typeof useSetup>;
