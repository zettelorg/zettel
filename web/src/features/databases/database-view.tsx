import "./databases.css";

import { useQuery } from "@tanstack/react-query";
import {
  useEffect,
  useEffectEvent,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";

import { errorMessage } from "@/api/errors";
import type { OwnSetup } from "@/api/rows";
import type { Database, PageId, PageNode, View, ViewId } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { readStored, writeStored } from "@/lib/storage";
import { NARROW_QUERY, useMediaQuery } from "@/lib/useMediaQuery";
import { Button, Callout, Tabs } from "@/ui";

import { focusStill } from "@/lib/focus";
import type { InText } from "./context";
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
  /** What draws a row beside its database. `null` where there is no room for that: each is opened whole. */
  beside: Beside | null;
  /** Where it is among the blocks of a text. `null` on its own page. */
  inText?: InText | null;
  /** What stands above the views, for the one that is open. */
  head?: (view: View) => ReactNode;
}

export interface Beside {
  /** A row is about to be drawn there. */
  onBeside: () => void;
  peek: (row: OpenRow, onClose: () => void, menu: ReactNode) => ReactNode;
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

/** Whether the keyboard is in there, or was on something that is gone by now. */
const isIn = (box: HTMLElement | null): boolean =>
  document.activeElement === document.body || box?.contains(document.activeElement) === true;

/**
 * The view that the person has chosen in a text, which holds for as long as the page shows the same one to everybody there:
 * `forAll>chosen`. Else it is that one.
 */
function chosenIn(stored: string | null, forAll: ViewId | null): string | null {
  const [over, chosen] = stored?.split(">") ?? [];
  return chosen !== undefined && over === (forAll ?? "") ? chosen : forAll;
}

/** The row that is beside the database. Each press that opens one is another `turn`, also of the same row. */
export interface OpenRow {
  id: PageId;
  turn: number;
}

function Opened(props: DatabaseViewProps & { database: Database }) {
  const { database: read, node, editable, onWhole, beside: room, inText = null, head } = props;
  const setup = useSetup(read);
  const waiting = useSyncExternalStore(setup.waiting.subscribe, setup.waiting.view);
  const database = useMemo(() => WaitingChanges.shownIn(read, waiting), [read, waiting]);
  const desk = useDesk(database);
  const isNarrow = useMediaQuery(NARROW_QUERY);
  // The view that the person has looked at last, on this computer.
  const name = VIEW + (inText?.key ?? database.id);
  const [stored, setWanted] = useState(() => readStored(name));
  const wanted = inText === null ? stored : chosenIn(stored, inText.view);
  // What somebody has set for a view is still there when they have looked at another one.
  const [owns, setOwns] = useState<Partial<Record<ViewId, OwnSetup>>>({});
  const [beside, setBeside] = useState<OpenRow | null>(null);
  const [box, setBox] = useState<HTMLDivElement | null>(null);
  const view = database.views.find(({ id }) => id === wanted) ?? database.views[0];
  const shown = view?.id;
  const before = useRef(shown);
  useEffect(() => {
    if (before.current === shown) return;
    before.current = shown;
    // Another view is drawn anew, and what had the keyboard can be gone with the one before. In a text it can be at work
    // elsewhere, while somebody else has another view shown here.
    if (isIn(box)) focusOn(box, '[role="tab"][aria-selected="true"]');
  }, [shown, box]);
  if (view === undefined) return null;
  const choose = (id: ViewId) => {
    const next = inText === null ? id : `${inText.view ?? ""}>${id}`;
    writeStored(name, next);
    setWanted(next);
  };
  const close = () => {
    setBeside(null);
    const rows = ["row", "card", "entry"].map((what) => `[data-${what}="${beside?.id}"]`);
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
        {head?.(view)}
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
          inText={inText}
          onOpen={(row) => {
            if (isNarrow || room === null) {
              onWhole(row);
              return;
            }
            room.onBeside();
            setBeside((now) => ({ id: row, turn: (now?.turn ?? 0) + 1 }));
          }}
          onView={choose}
        />
      </div>
      {beside !== null &&
        room?.peek(
          beside,
          close,
          <RowMenu
            key={beside.id}
            desk={desk}
            id={beside.id}
            title={desk.titleOf(beside.id)}
            editable={editable}
            onGone={close}
          />,
        )}
    </Tabs>
  );
}

/** A database: its views, one of them open. */
export function DatabaseView(props: DatabaseViewProps) {
  const { id: workspace } = useWorkspace();
  const asked = useQuery(databaseQuery(workspace, props.node.id));
  const isFailed = asked.data === undefined && asked.error !== null;
  const drawn = useEffectEvent(() => props.inText?.onDrawn());
  useEffect(() => {
    if (isFailed) drawn();
  }, [isFailed]);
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
