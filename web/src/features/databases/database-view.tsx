import "./databases.css";

import { useQuery } from "@tanstack/react-query";
import { useState, type ReactNode } from "react";

import { errorMessage } from "@/api/errors";
import type { Database, PageId, PageNode, ViewId } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { readStored, writeStored } from "@/lib/storage";
import { NARROW_QUERY, useMediaQuery } from "@/lib/useMediaQuery";
import { Button, Callout, Tabs } from "@/ui";

import { InView } from "./in-view";
import { databaseQuery } from "./queries";
import { useDesk } from "./use-database";
import { Waiting } from "./waiting";

export interface DatabaseViewProps {
  node: PageNode;
  editable: boolean;
  /** Opens a row as a page of its own. */
  onWhole: (row: PageId) => void;
  /** A row is about to be drawn beside the database. */
  onBeside: () => void;
  /** Draws a row beside its database. */
  peek: (row: PageId, onClose: () => void) => ReactNode;
}

const VIEW = "database-view:";

function Opened({
  database,
  node,
  editable,
  onWhole,
  onBeside,
  peek,
}: DatabaseViewProps & { database: Database }) {
  const desk = useDesk(database);
  const isNarrow = useMediaQuery(NARROW_QUERY);
  // The view that the person has looked at last, on this computer.
  const [wanted, setWanted] = useState(() => readStored(VIEW + database.id));
  const [beside, setBeside] = useState<PageId | null>(null);
  const view = database.views.find(({ id }) => id === wanted) ?? database.views[0];
  if (view === undefined) return null;
  const choose = (id: ViewId) => {
    writeStored(VIEW + database.id, id);
    setWanted(id);
  };
  return (
    <Tabs
      value={view.id}
      onValueChange={(id) => {
        const chosen = database.views.find((one) => one.id === id);
        if (chosen !== undefined) choose(chosen.id);
      }}
    >
      <InView
        key={`${view.id}:${view.layout}`}
        database={database}
        node={node}
        view={view}
        desk={desk}
        editable={editable}
        onOpen={(row) => {
          if (isNarrow) {
            onWhole(row);
            return;
          }
          onBeside();
          setBeside(row);
        }}
        onView={choose}
      />
      {beside !== null && peek(beside, () => setBeside(null))}
    </Tabs>
  );
}

/** A database on its page: its views, one of them open. */
export function DatabaseView(props: DatabaseViewProps) {
  const { id: workspace } = useWorkspace();
  const asked = useQuery(databaseQuery(workspace, props.node.id));
  if (asked.data !== undefined) return <Opened {...props} database={asked.data} />;
  if (asked.error === null) return <Waiting />;
  return (
    <Callout
      tone="danger"
      action={
        <Button size="sm" loading={asked.isFetching} onClick={() => void asked.refetch()}>
          Try again
        </Button>
      }
    >
      The rows could not be loaded. {errorMessage(asked.error)}
    </Callout>
  );
}
