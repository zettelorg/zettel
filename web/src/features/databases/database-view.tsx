import "./databases.css";

import { useQuery } from "@tanstack/react-query";
import { useEffect, useMemo, useRef, useState, useSyncExternalStore, type ReactNode } from "react";

import { errorMessage } from "@/api/errors";
import type { OwnSetup } from "@/api/rows";
import type { Database, PageId, PageNode, ViewId } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { readStored, writeStored } from "@/lib/storage";
import { NARROW_QUERY, useMediaQuery } from "@/lib/useMediaQuery";
import { Button, Callout, Tabs } from "@/ui";

import { focusStill } from "@/lib/focus";
import { InView } from "./in-view";
import { databaseQuery } from "./queries";
import { RowMenu } from "./row-menu";
import { useDesk } from "./use-database";
import { useSetup } from "./use-setup";
import { Waiting } from "./waiting";
import { WaitingChanges } from "./waiting-changes";

export interface DatabaseViewProps {
  node: PageNode;
  editable: boolean;
  /** Opens a row as a page of its own. */
  onWhole: (row: PageId) => void;
  /** A row is about to be drawn beside the database. */
  onBeside: () => void;
  /** Draws a row beside its database. */
  peek: (row: PageId, onClose: () => void, menu: ReactNode) => ReactNode;
}

const VIEW = "database-view:";

const nothing: OwnSetup = {};

/** Gives the keyboard to the first of these that is there, once what is changing now has been drawn. */
function focusOn(box: HTMLElement | null, ...wanted: readonly string[]): void {
  requestAnimationFrame(() =>
    requestAnimationFrame(() => {
      const found = wanted.map((one) => box?.querySelector<HTMLElement>(one));
      focusStill(found.find((one) => one != null));
    }),
  );
}

function Opened(props: DatabaseViewProps & { database: Database }) {
  const { database: read, node, editable, onWhole, onBeside, peek } = props;
  const setup = useSetup(read);
  const waiting = useSyncExternalStore(setup.waiting.subscribe, setup.waiting.view);
  const database = useMemo(() => WaitingChanges.shownIn(read, waiting), [read, waiting]);
  const desk = useDesk(database);
  const isNarrow = useMediaQuery(NARROW_QUERY);
  // The view that the person has looked at last, on this computer.
  const [wanted, setWanted] = useState(() => readStored(VIEW + database.id));
  // What somebody has set for a view is still there when they have looked at another one.
  const [owns, setOwns] = useState<Partial<Record<ViewId, OwnSetup>>>({});
  const [beside, setBeside] = useState<PageId | null>(null);
  const [box, setBox] = useState<HTMLDivElement | null>(null);
  const view = database.views.find(({ id }) => id === wanted) ?? database.views[0];
  const shown = view?.id;
  const before = useRef(shown);
  useEffect(() => {
    if (before.current === shown) return;
    before.current = shown;
    // Another view is drawn anew, and what had the keyboard can be gone with the one before.
    focusOn(box, '[role="tab"][aria-selected="true"]');
  }, [shown, box]);
  if (view === undefined) return null;
  const choose = (id: ViewId) => {
    writeStored(VIEW + database.id, id);
    setWanted(id);
  };
  const close = () => {
    setBeside(null);
    const rows = ["row", "card", "entry"].map((what) => `[data-${what}="${beside}"]`);
    focusOn(box, ...rows, "[data-active]", '[data-card][tabindex="0"]', '[role="tab"]');
  };
  return (
    <Tabs
      value={view.id}
      onValueChange={(id) => {
        const chosen = database.views.find((one) => one.id === id);
        if (chosen !== undefined) choose(chosen.id);
      }}
    >
      <div ref={setBox} className="contents">
        <InView
          key={`${view.id}:${view.layout}`}
          database={database}
          node={node}
          view={view}
          desk={desk}
          editable={editable}
          own={owns[view.id] ?? nothing}
          setup={setup}
          setOwn={(own) =>
            setOwns((now) => ({
              ...now,
              [view.id]: typeof own === "function" ? own(now[view.id] ?? nothing) : own,
            }))
          }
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
      </div>
      {beside !== null &&
        peek(
          beside,
          close,
          <RowMenu
            key={beside}
            desk={desk}
            id={beside}
            title={desk.titleOf(beside)}
            editable={editable}
            onGone={close}
          />,
        )}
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
