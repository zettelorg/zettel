import { type QueryClient, useQueryClient } from "@tanstack/react-query";
import { useMemo, useState } from "react";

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
  Property,
  PropertyId,
  View,
  ViewId,
  WorkspaceId,
} from "@/api/types";
import { type Look, sayLook } from "@/api/views";
import { useWorkspace } from "@/app/session";
import { showToast } from "@/ui";

import { databaseQuery } from "./queries";
import { type ViewChange, WaitingChanges } from "./waiting-changes";

const W = "/api/workspaces/{workspace_id}";
const D = `${W}/databases/{page_id}`;

interface Send<Answer> {
  /** What did not happen, if it did not: "The column was not renamed." */
  notDone: string;
  /** Sends it, once every change before it was answered. It gets the database as it is by then. */
  send: (now: Database) => Promise<Answer>;
  /** Puts the answer in the place of what was there. Without it the next change waits until the database has been read again. */
  put?: (now: Database, answer: Answer) => Database;
  /** Who made the change says its failure itself. */
  isSaid?: boolean;
}

/** A database with another view in the place of the one that it had. */
const withView = (database: Database, next: View): Database => ({
  ...database,
  views: database.views.map((view) => (view.id === next.id ? next : view)),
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

/** Sends the changes of one database one after the other, and has it asked for again after each of them. */
function sender(
  client: QueryClient,
  database: Database,
  workspace: WorkspaceId,
  all: WaitingChanges,
) {
  const { queryKey } = databaseQuery(workspace, database.id);
  const readAgain = () => client.invalidateQueries({ queryKey: keys.properties(workspace) });
  return async <Answer>({ notDone, send, put, isSaid }: Send<Answer>): Promise<Answer | null> => {
    try {
      const answer = await all.turn(async () => {
        const made = await send(client.getQueryData(queryKey) ?? database);
        if (put === undefined) await readAgain();
        else {
          // What is just being read can be from before.
          await client.cancelQueries({ queryKey, exact: true });
          client.setQueryData(queryKey, (now) => now && put(now, made));
        }
        return made;
      });
      if (put !== undefined) await readAgain();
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
export function useSetup(database: Database) {
  const { id: workspace_id } = useWorkspace();
  const client = useQueryClient();
  const [first] = useState(database);
  return useMemo(() => {
    const page_id = first.id;
    const path = { workspace_id, page_id };
    const waiting = new WaitingChanges();
    const run = sender(client, first, workspace_id, waiting);
    const changeView = (view: View, change: ViewChange<ChangeView>, isSaid = false) =>
      run({
        notDone: "The view was not changed.",
        send: ({ views }) =>
          request(`PATCH ${D}/views/{view_id}`, {
            path: { ...path, view_id: view.id },
            body: change(views.find(({ id }) => id === view.id) ?? view),
          }),
        put: (now, answer) => withView(now, answer.view),
        isSaid,
      });
    const waitingFor = (isShown: boolean) => async (view: View, change: ViewChange<Look>) => {
      const said = (now: View) => sayLook(change(now));
      const done = waiting.add({ view: view.id, change: said, isShown });
      await changeView(view, said).finally(done);
    };
    const property = (property_id: PropertyId) => ({ workspace_id, property_id });
    return {
      waiting,
      /** Changes how a view looks, and shows it at once: for what says nothing about which rows there are. */
      look: waitingFor(true),
      /** The same for what changes the rows: only the menu says at once what was asked for. */
      ask: waitingFor(false),
      changeView,
      addView: (make: (now: Database) => NewView, isSaid = false) =>
        run({
          notDone: "The view was not made.",
          send: (now) => request(`POST ${D}/views`, { path, body: make(now) }),
          isSaid,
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
      /** A column that there is by then, or a new one. */
      findColumn: (
        find: (now: Database) => Property | undefined,
        make: (now: Database) => NewColumn,
      ) =>
        run<Pick<Property, "id">>({
          notDone: "The column was not made.",
          send: (now) => {
            const found = find(now);
            return found === undefined
              ? request(`POST ${D}/columns`, { path, body: make(now) })
              : Promise.resolve(found);
          },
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
  }, [client, workspace_id, first]);
}

export type Setup = ReturnType<typeof useSetup>;
