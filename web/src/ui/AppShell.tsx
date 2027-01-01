import { Drawer } from "@base-ui/react/drawer";
import { PanelLeft } from "lucide-react";
import {
  createContext,
  use,
  useEffect,
  useId,
  useMemo,
  useRef,
  type CSSProperties,
  type FocusEvent,
  type ReactNode,
} from "react";

import { focusStill } from "../lib/focus";
import { useControllable } from "../lib/useControllable";
import { NARROW_QUERY, useMediaQuery } from "../lib/useMediaQuery";
import { cx } from "./cx";
import { IconButton } from "./IconButton";
import { scrim } from "./recipes";
import { SplitPane } from "./SplitPane";

export interface AppShellState {
  /** True on a narrow screen, where the sidebar is a drawer over the page. */
  sidebarIsDrawer: boolean;
  /** Closes the drawer. Call it after navigating from the sidebar. It does nothing when wide. */
  closeSidebar: () => void;
}

/** Nearly as wide as the main area, for a page beside a page. */
const WIDE_PANEL: CSSProperties & { "--panel-w": string } = {
  "--panel-w": "clamp(340px, 40vw, 640px)",
};

const AppShellContext = createContext<AppShellState>({
  sidebarIsDrawer: false,
  closeSidebar: () => undefined,
});

/** For anything rendered inside an `AppShell` slot. */
export function useAppShell(): AppShellState {
  return use(AppShellContext);
}

/**
 * The drawer's state on a narrow screen. The shell keeps it, or its owner does, and then also
 * takes the requests to change it: a drawer nothing can close would cover the page for good.
 */
type SidebarState =
  | { sidebarOpen: boolean; onSidebarOpenChange: (open: boolean) => void }
  | { sidebarOpen?: undefined; onSidebarOpenChange?: (open: boolean) => void };

export type AppShellProps = SidebarState & {
  /** The sidebar's content. It is remounted when the window crosses the narrow width. */
  sidebar: ReactNode;
  /** The top bar's content, after the button that opens the drawer on a narrow screen. */
  topBar: ReactNode;
  /** The main area. It scrolls by itself and is never remounted by the shell. */
  children: ReactNode;
  /**
   * A panel beside the main area, such as comments. Below 1000px it is a sheet under the main
   * area, which keeps the rest of the height and scrolls there, so nothing is covered.
   */
  panel?: ReactNode;
  sidebarLabel?: string;
  panelLabel?: string;
  /** `wide` leaves the panel nearly as much room as the main area. */
  panelWidth?: "usual" | "wide";
  /** Remembers the sidebar's width in this browser under this key. */
  sidebarStorageKey?: string;
};

/**
 * A panel that closes with focus inside it would leave focus on nothing. Focus then goes back to
 * where it was before it entered the panel, usually the button that opened it, or to the main
 * area when that is gone.
 */
function usePanelFocusReturn(hasPanel: boolean, main: { current: HTMLElement | null }) {
  const held = useRef(false);
  const cameFrom = useRef<HTMLElement | null>(null);
  useEffect(() => {
    if (hasPanel || !held.current) return;
    held.current = false;
    const lost = document.activeElement === null || document.activeElement === document.body;
    if (!lost) return;
    const back = cameFrom.current?.isConnected === true ? cameFrom.current : main.current;
    focusStill(back);
  }, [hasPanel, main]);
  return {
    onFocus(event: FocusEvent<HTMLElement>) {
      const from = event.relatedTarget;
      if (from instanceof HTMLElement && !event.currentTarget.contains(from)) {
        cameFrom.current = from;
      }
      held.current = true;
    },
    onBlur(event: FocusEvent<HTMLElement>) {
      // Focus moved on to something outside the panel. With no target it may be the panel going.
      const to = event.relatedTarget;
      if (to instanceof Node && !event.currentTarget.contains(to)) held.current = false;
    },
  };
}

/** It reaches three edges of the screen, and keeps what a phone needs of each for itself. */
const sidebarSurface =
  "flex h-full min-h-0 flex-col overflow-y-auto bg-sidebar pt-[max(0.5rem,var(--safe-top))] pr-2 pb-[max(0.5rem,var(--safe-bottom))] pl-[max(0.5rem,var(--safe-left))] text-sm";

/**
 * The frame of the app: sidebar, top bar, main area and an optional right-hand panel. It holds
 * slots only and knows nothing about routes or data.
 */
export function AppShell({
  sidebar,
  topBar,
  children,
  panel,
  sidebarLabel = "Sidebar",
  panelLabel = "Details",
  panelWidth = "usual",
  sidebarOpen,
  onSidebarOpenChange,
  sidebarStorageKey,
}: AppShellProps) {
  const narrow = useMediaQuery(NARROW_QUERY);
  const mainId = useId();
  const [wanted, setOpen] = useControllable(sidebarOpen, false, onSidebarOpenChange);
  const open = narrow && wanted;
  // Widening the window puts the sidebar back in its column. An open drawer is then closed for
  // good, so that narrowing the window again does not open it by itself.
  useEffect(() => {
    if (!wanted) return;
    const narrowList = window.matchMedia(NARROW_QUERY);
    const closeWhenWide = () => {
      if (!narrowList.matches) setOpen(false);
    };
    narrowList.addEventListener("change", closeWhenWide);
    return () => {
      narrowList.removeEventListener("change", closeWhenWide);
    };
  }, [wanted, setOpen]);
  const mainRef = useRef<HTMLElement>(null);
  const panelFocus = usePanelFocusReturn(panel != null, mainRef);
  const state = useMemo(
    () => ({ sidebarIsDrawer: narrow, closeSidebar: () => setOpen(false) }),
    [narrow, setOpen],
  );

  return (
    <AppShellContext value={state}>
      <Drawer.Root open={open} onOpenChange={setOpen} swipeDirection="left">
        <a
          href={`#${mainId}`}
          className="sr-only focus:not-sr-only focus:fixed focus:top-2 focus:left-2 focus:z-(--layer-skip-link) focus:rounded-sm focus:bg-surface focus:px-3 focus:py-2 focus:text-sm focus:font-medium focus:shadow-md"
        >
          Skip to content
        </a>
        <SplitPane
          collapsed={narrow}
          {...(sidebarStorageKey !== undefined && { storageKey: sidebarStorageKey })}
          // The landmark of the sidebar, which holds the handle that resizes it too.
          paneLabel={sidebarLabel}
          pane={<div className={sidebarSurface}>{sidebar}</div>}
          // The token that every width of the panel comes from.
          style={panelWidth === "wide" ? WIDE_PANEL : undefined}
          // The main area keeps 360px, and the panel its own width beside it.
          className={cx(
            "h-full bg-canvas text-ink [--split-min-content:360px]",
            panel != null && "wide:[--split-min-content:calc(360px+var(--panel-w))]",
          )}
        >
          <div
            className={cx(
              "grid h-full min-w-0 grid-rows-[auto_minmax(0,1fr)] pr-(--safe-right)",
              // Beside its column the sidebar keeps the left edge of the screen.
              narrow && "pl-(--safe-left)",
            )}
          >
            <header className="flex h-[calc(var(--topbar-h)+var(--safe-top))] min-w-0 items-center gap-1.5 px-1.5 pt-(--safe-top) shell:px-3">
              {narrow && (
                <Drawer.Trigger render={<IconButton icon={PanelLeft} label="Open sidebar" />} />
              )}
              <div className="flex min-w-0 flex-1 items-center gap-1.5">{topBar}</div>
            </header>
            <div className="flex min-h-0 min-w-0 flex-col wide:flex-row">
              <main
                ref={mainRef}
                id={mainId}
                tabIndex={-1}
                // The last of a screen ends above the bar at the bottom of a phone, and scrolls
                // under it on the way there. Under a sheet the panel is the one at the bottom.
                // `relative`: words for a screen reader are `absolute`, and only what they are placed in
                // clips them. Without it they would make the page as long as the screen, and it would scroll.
                className={cx(
                  "relative min-h-0 min-w-0 flex-1 overflow-y-auto outline-none",
                  panel == null ? "pb-(--safe-bottom)" : "wide:pb-(--safe-bottom)",
                )}
              >
                {children}
              </main>
              {panel != null && (
                <aside
                  {...panelFocus}
                  aria-label={panelLabel}
                  className="flex h-[58%] min-h-0 shrink-0 flex-col overflow-hidden rounded-t-lg border-t border-line-strong bg-canvas pb-(--safe-bottom) text-sm wide:h-auto wide:w-panel wide:rounded-none wide:border-t-0 wide:border-l wide:border-line"
                >
                  {panel}
                </aside>
              )}
            </div>
          </div>
        </SplitPane>
        {narrow && (
          <Drawer.Portal>
            <Drawer.Backdrop className={scrim} />
            <Drawer.Viewport className="fixed inset-0 z-(--layer-overlay)">
              <Drawer.Popup className="fixed inset-y-0 left-0 w-[min(19rem,86vw)] translate-x-(--drawer-swipe-movement-x) shadow-lg outline-none transition-transform duration-(--dur-base) data-starting-style:-translate-x-full data-ending-style:-translate-x-full data-swiping:duration-0">
                <Drawer.Title className="sr-only">{sidebarLabel}</Drawer.Title>
                <Drawer.Content className={sidebarSurface}>{sidebar}</Drawer.Content>
                <Drawer.Close className="sr-only focus:not-sr-only focus:absolute focus:top-2 focus:right-2 focus:rounded-sm focus:bg-surface focus:px-2 focus:py-1 focus:text-xs focus:font-medium focus:shadow-md">
                  Close sidebar
                </Drawer.Close>
              </Drawer.Popup>
            </Drawer.Viewport>
          </Drawer.Portal>
        )}
      </Drawer.Root>
    </AppShellContext>
  );
}
