import {
  type KeyboardEvent,
  lazy,
  Suspense,
  useEffect,
  useEffectEvent,
  useId,
  useState,
  useSyncExternalStore,
} from "react";

import { errorCode, errorMessage } from "@/api/errors";
import type { OwnSetup } from "@/api/rows";
import type { Database, PageId, PageNode, SearchRows, View, ViewId } from "@/api/types";
import { UnsavedValues } from "@/features/properties";
import { modKey } from "@/lib/platform";
import { NARROW_QUERY, useMediaQuery } from "@/lib/useMediaQuery";
import { Callout, showToast, TabPanel, VisuallyHidden } from "@/ui";

import { daysIn, firstWeekday, type Span, spanNow } from "./calendar/span";
import { type InText, ShownDatabase, type Shown } from "./context";
import type { Desk } from "./desk";
import type { Undone } from "./history";

import { NoRows } from "./no-rows";
import { fromStart } from "./setup/from-filters";
import { firstTest } from "./setup/tests";
import { TableView } from "./table/table-view";
import { OwnBar, Toolbar } from "./toolbar";
import { questionOf, rowsDependOn, useDeskView, useSheet } from "./use-database";
import type { Setup } from "./use-setup";
import { useToday } from "./use-today";
import { ViewTabs } from "./view-tabs";
import { RowsState, Waiting } from "./waiting";
import { WaitingChanges } from "./waiting-changes";

const BoardView = lazy(async () => ({ default: (await import("./board/board-view")).BoardView }));
const CalendarView = lazy(async () => ({
  default: (await import("./calendar/calendar-view")).CalendarView,
}));

/** What is looked at of a key that was pressed, whether React or the browser tells of it. */
type Key = Pick<KeyboardEvent, "key" | "ctrlKey" | "metaKey" | "defaultPrevented"> & {
  target: EventTarget | null;
};

/** Whether a key asks for an undo that nobody has answered, and that is not about the text of a field. */
export function isUndoKey(event: Key): boolean {
  const isField = event.target instanceof HTMLElement && event.target.matches("input, textarea");
  const isUndo = event.key.toLowerCase() === "z" && (event.ctrlKey || event.metaKey);
  return isUndo && !isField && !event.defaultPrevented;
}

/** What is said about an undo. That it worked is to be seen, and is only read out. */
function sayUndone(undone: Undone, verb: "undo" | "redo"): string {
  if (undone.is === "done") return `${verb === "undo" ? "Undone" : "Done again"}: ${undone.what}`;
  if (undone.is === "nothing") return `There is nothing to ${verb}.`;
  if (undone.is === "lost") {
    showToast({
      title: `The server did not answer: ${undone.what}`,
      description: `Press ${modKey()} ${verb === "undo" ? "Z" : "Shift Z"} to try it again.`,
      tone: "danger",
    });
    return "";
  }
  const code = errorCode(undone.error);
  const isTaken = code === "value_changed" || code === "title_changed";
  const isUnsure = undone.is === "failed" && undone.wasLost;
  showToast({
    title: `${undone.is === "partly" ? "Only partly" : "Not"} changed back: ${undone.what}`,
    description: isUnsure
      ? "The try before was made after all, or somebody has changed it since. Look at what is there now."
      : isTaken
        ? "Somebody has changed it since."
        : errorMessage(undone.error),
    tone: "danger",
  });
  return "";
}

/** The days that a calendar asks for, whole weeks. Any other view asks for none. */
function withSpan(question: SearchRows, view: View, span: Span): SearchRows {
  if (view.layout !== "calendar") return question;
  const days = daysIn(span, firstWeekday());
  const [from, to] = [days[0], days.at(-1)];
  return {
    ...question,
    ...(from !== undefined && { from }),
    ...(to !== undefined && { to }),
  };
}

const missing: Record<NonNullable<View["missing"]>, string> = {
  group_by: "The column that this board was grouped by is gone",
  date_property: "The date that this calendar went by is gone",
};

/** The values that somebody has typed and that are not stored. They stay in sight whatever view is shown. */
function Unsaved({ desk }: { desk: Desk }) {
  const { unsaved } = useDeskView(desk);
  return (
    <UnsavedValues
      unsaved={unsaved}
      nameOf={({ page, column }) => `${desk.columnName(column)} of ${desk.titleOf(page)}`}
      onAgain={({ change, key }) => void desk.writes.again(change, key)}
      onDrop={({ change, key }) => desk.drop(change, key)}
    />
  );
}

function Body({ layout }: { layout: View["layout"] }) {
  switch (layout) {
    case "table":
      return <TableView />;
    case "board":
      return <BoardView />;
    case "calendar":
      return <CalendarView />;
  }
}

/** Beside a layout, whose code can come later than the rows: this is there when that is. */
function Arrived({ onArrived }: { onArrived: () => void }) {
  const arrived = useEffectEvent(onArrived);
  useEffect(() => arrived(), []);
  return null;
}

export interface InViewProps {
  database: Database;
  node: PageNode;
  view: View;
  desk: Desk;
  editable: boolean;
  /** What the person has set for themselves. */
  own: OwnSetup;
  setOwn: Shown["setOwn"];
  setup: Setup;
  onOpen: (row: PageId) => void;
  onView: (view: ViewId) => void;
  inText: InText | null;
}

/** One view, with its tools. */
export function InView(props: InViewProps) {
  const { database, node, view, desk, editable, own, setOwn, setup, onOpen, onView, inText } =
    props;
  const how = useId();
  const [filtering, setFiltering] = useState(false);
  const [span, setSpan] = useState<Span>(() => spanNow("month"));
  const [said, setSaid] = useState("");
  const waiting = useSyncExternalStore(setup.waiting.subscribe, setup.waiting.view);
  const isNarrow = useMediaQuery(NARROW_QUERY);
  const isCoarse = useMediaQuery("(pointer: coarse)");
  const question = withSpan(questionOf(database, view, own), view, span);
  // A calendar is read whole: a day that says nothing would look like one with nothing on it.
  const first = view.layout === "calendar" ? 1000 : null;
  const depends = rowsDependOn(database, view, question, useToday());
  const [sheet, rows] = useSheet(desk, question, depends, first);

  const isLost = rows.state.is === "failed" && rows.sets.length === 0;
  const drawn = useEffectEvent(() => inText?.onDrawn());
  useEffect(() => {
    if (isLost) drawn();
  }, [isLost]);

  const groupedBy = database.columns.find(({ id }) => id === view.group_by);
  const placeOf: Shown["placeOf"] = (set) => {
    const group = rows.sets.find(({ key }) => key === set)?.group ?? null;
    const inGroup =
      group === null || groupedBy === undefined
        ? null
        : { property: groupedBy, value: group.value };
    return { set, spot: "end", ...fromStart(database, { ...view, ...own }, inGroup) };
  };
  const shown: Shown = {
    database,
    node,
    view,
    asked: WaitingChanges.askedOf(view, waiting),
    own,
    setOwn,
    span,
    setSpan,
    desk,
    sheet,
    rows,
    setup,
    inText,
    how,
    editable,
    isTouched: isNarrow || isCoarse,
    onOpen: (id) => {
      const page = desk.pageOf(id);
      if (page !== null) onOpen(page);
    },
    onFilter: (column) => {
      const property = database.columns.find(({ id }) => id === column) ?? null;
      setOwn({ ...own, filters: [...(own.filters ?? view.filters), firstTest(property)] });
      setFiltering(true);
    },
    placeOf,
    say: setSaid,
    undo: () => void desk.history.undo().then((undone) => setSaid(sayUndone(undone, "undo"))),
    redo: () => void desk.history.redo().then((undone) => setSaid(sayUndone(undone, "redo"))),
  };
  return (
    <ShownDatabase value={shown}>
      <div className="db-views-line flex items-center justify-between gap-x-4 gap-y-1 pb-1.5">
        <ViewTabs database={database} setup={setup} editable={editable} onMade={onView} />
        <Toolbar filtering={filtering} setFiltering={setFiltering} />
      </div>
      <OwnBar onMade={onView} />
      {view.missing !== undefined && (
        <Callout className="my-2">
          {missing[view.missing]}, so the rows are shown as a table. Choose another column under
          “View”, or bring that one back where columns are added.
        </Callout>
      )}
      <Unsaved desk={desk} />
      <TabPanel
        value={view.id}
        tabIndex={-1}
        className="outline-none"
        onKeyDown={(event) => {
          // The table hears its own keys. A field has an undo of its own.
          if (!isUndoKey(event)) return;
          event.preventDefault();
          (event.shiftKey ? shown.redo : shown.undo)();
        }}
      >
        {rows.state.is === "ready" || rows.sets.length > 0 ? (
          <Suspense fallback={<Waiting />}>
            <Body layout={view.layout} />
            <Arrived onArrived={() => inText?.onDrawn()} />
          </Suspense>
        ) : (
          <Waiting />
        )}
        <NoRows />
        <RowsState />
      </TabPanel>
      <VisuallyHidden>
        <span role="status">{said}</span>
      </VisuallyHidden>
    </ShownDatabase>
  );
}
