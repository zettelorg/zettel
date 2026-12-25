import { FileText, Inbox, Plus, Search, Settings, X } from "lucide-react";
import { useState, type KeyboardEvent } from "react";

import { useRowWindow } from "../lib/rowWindow";
import { NARROW_QUERY, useMediaQuery } from "../lib/useMediaQuery";
import { AppShell, AvatarGroup, Badge, Button, cx, Icon, IconButton, Kbd, SplitPane } from "../ui";
import { galleryParam, Specimen, Stack } from "./parts";

const ROW_COUNT = 10_000;
const PAGE = 10;

const keyMoves: Record<string, (active: number) => number> = {
  ArrowDown: (active) => active + 1,
  ArrowUp: (active) => active - 1,
  PageDown: (active) => active + PAGE,
  PageUp: (active) => active - PAGE,
  Home: () => 0,
  End: () => ROW_COUNT - 1,
};

function LongList() {
  const rowHeight = useMediaQuery(`${NARROW_QUERY}, (pointer: coarse)`) ? 40 : 30;
  const [active, setActive] = useState(0);
  const { scrollRef, totalHeight, rows, scrollToIndex } = useRowWindow({
    count: ROW_COUNT,
    rowHeight,
    pinnedIndex: active,
  });

  function onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    const move = keyMoves[event.key];
    if (move === undefined) return;
    event.preventDefault();
    const next = Math.min(Math.max(move(active), 0), ROW_COUNT - 1);
    setActive(next);
    scrollToIndex(next);
  }

  return (
    <div className="w-full max-w-sm">
      <div
        ref={scrollRef}
        role="listbox"
        aria-label="Ten thousand pages"
        aria-activedescendant={`gallery-row-${active}`}
        tabIndex={0}
        onKeyDown={onKeyDown}
        className="h-72 overflow-y-auto rounded-md bg-sidebar p-0 -outline-offset-2"
      >
        <div style={{ height: totalHeight }} className="relative">
          {rows.map(({ index, top }) => (
            <div
              key={index}
              id={`gallery-row-${index}`}
              role="option"
              aria-selected={index === active}
              aria-posinset={index + 1}
              aria-setsize={ROW_COUNT}
              style={{ top, height: rowHeight }}
              className={cx(
                "absolute inset-x-1 flex items-center gap-1.5 rounded-sm px-1.5 text-sm text-ink-muted",
                index === active && "bg-selected font-semibold text-selected-ink",
              )}
            >
              <Icon icon={FileText} />
              <span className="truncate">Page {index + 1}</span>
            </div>
          ))}
        </div>
      </div>
      <p className="mt-2 text-xs text-ink-muted tabular-nums">
        {rows.length} of {ROW_COUNT.toLocaleString("en")} rows in the DOM. Row {active + 1} is
        active.
      </p>
    </div>
  );
}

function ShellSidebar() {
  return (
    <>
      <div className="flex h-9 items-center gap-2 px-1.5 text-base font-semibold">
        <span className="grid size-5 place-items-center rounded-xs bg-accent text-2xs font-bold text-on-accent">
          F
        </span>
        Fernhill
      </div>
      <div className="my-1 flex h-control items-center gap-2 rounded-sm bg-hover px-2 text-ink-muted">
        <Icon icon={Search} />
        <span className="flex-1">Search</span>
        <Kbd>Ctrl K</Kbd>
      </div>
      {["Inbox", "New page", "Release checklist", "Weekly notes"].map((label, index) => (
        <div
          key={label}
          className={cx(
            "mb-px flex h-row items-center gap-1.5 rounded-sm px-1.5 text-ink-muted",
            index === 2 && "bg-selected font-semibold text-selected-ink",
          )}
        >
          <Icon icon={index === 0 ? Inbox : index === 1 ? Plus : FileText} />
          <span className="flex-1 truncate">{label}</span>
          {index === 0 && <Badge>3</Badge>}
        </div>
      ))}
      <div className="mt-auto flex h-row items-center gap-1.5 px-1.5 text-ink-muted">
        <Icon icon={Settings} /> Settings and members
      </div>
    </>
  );
}

function ShellDemo() {
  const [panel, setPanel] = useState(true);
  const [drawer, setDrawer] = useState(galleryParam("open") === "drawer");
  return (
    <div className="h-[30rem] w-full overflow-hidden rounded-lg border border-line [transform:translateZ(0)]">
      <AppShell
        sidebarOpen={drawer}
        onSidebarOpenChange={setDrawer}
        sidebar={<ShellSidebar />}
        topBar={
          <>
            <span className="min-w-0 flex-1 truncate text-sm font-medium">Release checklist</span>
            <AvatarGroup
              label="Viewing now"
              people={[
                { name: "Tobin Reyes", tone: "cursor-1" },
                { name: "Ines Varga", tone: "cursor-2" },
              ]}
            />
            <Button onClick={() => setPanel(!panel)}>{panel ? "Hide panel" : "Show panel"}</Button>
          </>
        }
        panel={
          panel ? (
            <>
              <div className="flex h-topbar shrink-0 items-center gap-1.5 pr-2 pl-3.5">
                <h4 className="flex-1 text-base font-semibold">Comments</h4>
                <IconButton icon={X} label="Close comments" onClick={() => setPanel(false)} />
              </div>
              <p className="m-3 rounded-md bg-sunken p-3 text-ink-muted">The panel slot.</p>
            </>
          ) : undefined
        }
      >
        <div className="mx-auto max-w-measure px-gutter py-8">
          <h4 className="text-h1 leading-tight font-bold tracking-title">Release checklist</h4>
          <p className="mt-3 text-body leading-body text-pretty">
            The main area scrolls on its own. Drag the edge of the sidebar, or focus it and use the
            arrow keys. Below 760px the sidebar becomes a drawer and the panel a sheet.
          </p>
        </div>
      </AppShell>
    </div>
  );
}

export function Layout() {
  return (
    <Stack>
      <Specimen
        title="AppShell"
        note="Sidebar, top bar, main area and a right-hand panel. Slots only."
      >
        <ShellDemo />
      </Specimen>
      <Specimen
        title="SplitPane"
        note="Arrow keys move the edge, Home and End go to the limits, Enter resets."
      >
        <div className="h-40 w-full overflow-hidden rounded-lg border border-line">
          <SplitPane
            defaultSize={180}
            minSize={120}
            maxSize={320}
            label="Resize the example pane"
            pane={<div className="h-full bg-sidebar p-3 text-sm text-ink-muted">Pane</div>}
          >
            <div className="h-full p-3 text-sm text-ink-muted">Content</div>
          </SplitPane>
        </div>
      </Specimen>
      <Specimen
        title="useRowWindow"
        note="Click the list, then use the arrow keys, Page Up and Down, Home and End."
      >
        <LongList />
      </Specimen>
    </Stack>
  );
}
