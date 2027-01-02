import { useEffect, useEffectEvent, useMemo, useRef, useState, useSyncExternalStore } from "react";

import { type OwnSetup, sayRowsOf } from "@/api/rows";
import type { Database, Day, SearchRows, View, WorkspaceEvent } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { Living } from "@/features/properties";
import { useWorkspaceEvents } from "@/features/tree";

import { Desk } from "./desk";
import { requestsOf } from "./requests";
import type { Sheet, SheetView } from "./rows/sheet";
import { wholeOf } from "./setup/tests";

/** Those that somebody has open, or that still have something to send. */
const living = new Living<Desk>();

/** Who hears for each desk what others change: the first one that shows it, for all of them. */
const hearing = new WeakMap<Desk, object[]>();

/** The desk of a database: one for as long as it is open. It hears what others change. */
export function useDesk(database: Database): Desk {
  const { id: workspace } = useWorkspace();
  const [desk] = useState(() =>
    living.of(
      `${workspace}:${database.id}`,
      () => new Desk(database, requestsOf(workspace, database.id)),
    ),
  );
  useEffect(() => desk.now(database), [desk, database]);
  // Somebody looks, so what comes back has somebody to be shown to.
  useSyncExternalStore(desk.writes.subscribe, desk.writes.view);
  useEffect(() => void desk.restore(), [desk]);
  const [me] = useState(() => ({}));
  useEffect(() => {
    hearing.set(desk, [...(hearing.get(desk) ?? []), me]);
    const letGo = living.hold(desk);
    return () => {
      hearing.set(
        desk,
        (hearing.get(desk) ?? []).filter((one) => one !== me),
      );
      letGo();
    };
  }, [desk, me]);
  useWorkspaceEvents((event) => {
    if (hearing.get(desk)?.[0] === me) hear(desk, event);
  });
  return desk;
}

/** What an event means for the rows. Of a column or a view that is another one, the database itself is asked first. */
function hear(desk: Desk, event: WorkspaceEvent): void {
  switch (event.type) {
    case "values_changed":
    case "pages_changed":
      desk.changed(event.page_ids);
      return;
    case "pages_removed":
      desk.gone(event.page_ids);
      return;
    case "ready":
    case "resync":
    case "tree_changed":
    case "access_changed":
      desk.reload();
      return;
    case "tags_changed":
    case "members_changed":
      // Their names are in the rows.
      desk.reload();
      return;
    case "properties_changed":
    case "spaces_changed":
    case "workspace_changed":
    case "favorites_changed":
    case "inbox_changed":
      return;
  }
}

/** The question for the rows of a view, as somebody looks at it. */
export const questionOf = (database: Database, view: View, own: OwnSetup): SearchRows =>
  sayRowsOf(view.id, wholeOf(database, own));

/**
 * All that a view says about its rows, as text. While it is the same, so are the rows: a wider column asks for nothing. The
 * options are in it, because the names and the colours of them come with the rows.
 */
export function rowsDependOn(
  database: Database,
  view: View,
  question: SearchRows,
  day: Day,
): string {
  const { group_by, date_property, fits, filters, filter_groups, sorts, hidden, layout } = view;
  const of = { group_by, date_property, fits, filters, filter_groups, sorts, hidden, layout };
  return JSON.stringify([of, database.columns, question, day]);
}

/**
 * The rows that a question finds, for as long as they are shown. Another question asks for others in their place. `first`
 * says how many are read at once, where that is not left to the server.
 */
export function useSheet(
  desk: Desk,
  question: SearchRows,
  depends: string,
  first: number | null,
): [Sheet, SheetView] {
  const [sheet] = useState(() => desk.sheet(question, first));
  useEffect(() => desk.show(sheet), [desk, sheet]);
  const turn = useEffectEvent(() => sheet.turn(question));
  const asked = useRef(depends);
  useEffect(() => {
    if (asked.current === depends) return;
    asked.current = depends;
    turn();
  }, [depends]);
  const rows = useSyncExternalStore(sheet.subscribe, sheet.view);
  return useMemo(() => [sheet, rows], [sheet, rows]);
}

/** The values that are on their way, and those that did not get there. */
export const useDeskView = ({ writes }: Desk) =>
  useSyncExternalStore(writes.subscribe, writes.view);
