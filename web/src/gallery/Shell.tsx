import { FileText, Inbox, Plus, Search, Settings, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import { focusStill } from "../lib/focus";
import { AppShell, AvatarGroup, Badge, Button, cx, Icon, IconButton, Kbd, TextField } from "../ui";
import { galleryParam } from "./parts";

const SIDEBAR_KEY = "gallery.sidebar";

/** `?sidebar=440` is the width a user might have saved on a wider screen. */
const askedWidth = galleryParam("sidebar");
if (askedWidth !== null) window.localStorage.setItem(SIDEBAR_KEY, askedWidth);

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

/**
 * The shell with stand-in content. `?panel=0` starts without the panel, `?open=drawer` with the
 * drawer open, `?sidebar=440` with the sidebar that wide, and `?focus=last` with focus on the last
 * field of the main area.
 */
export function ShellDemo() {
  const [panel, setPanel] = useState(galleryParam("panel") !== "0");
  const [drawer, setDrawer] = useState(galleryParam("open") === "drawer");
  const lastField = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (galleryParam("focus") === "last") focusStill(lastField.current);
  }, []);
  return (
    <AppShell
      sidebarStorageKey={SIDEBAR_KEY}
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
          arrow keys. Below 760px the sidebar becomes a drawer, and below 1000px the panel is a
          sheet under the main area.
        </p>
        <div className="mt-6 grid gap-4">
          <TextField label="Owner" defaultValue="Mara Kessler" />
          <TextField label="Reviewer" defaultValue="Ines Varga" />
          <TextField label="Release date" defaultValue="31 January" ref={lastField} />
        </div>
      </div>
    </AppShell>
  );
}
