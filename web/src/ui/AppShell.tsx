import { Drawer } from "@base-ui/react/drawer";
import { PanelLeft } from "lucide-react";
import {
  createContext,
  use,
  useCallback,
  useEffect,
  useId,
  useMemo,
  useState,
  type ReactNode,
} from "react";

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

const AppShellContext = createContext<AppShellState>({
  sidebarIsDrawer: false,
  closeSidebar: () => undefined,
});

/** For anything rendered inside an `AppShell` slot. */
export function useAppShell(): AppShellState {
  return use(AppShellContext);
}

export interface AppShellProps {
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
  /** The drawer's state on a narrow screen. Leave both out to let the shell keep it. */
  sidebarOpen?: boolean;
  onSidebarOpenChange?: (open: boolean) => void;
  /** Remembers the sidebar's width in this browser under this key. */
  sidebarStorageKey?: string;
}

const sidebarSurface = "flex h-full min-h-0 flex-col overflow-y-auto bg-sidebar p-2 text-sm";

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
  sidebarOpen,
  onSidebarOpenChange,
  sidebarStorageKey,
}: AppShellProps) {
  const narrow = useMediaQuery(NARROW_QUERY);
  const mainId = useId();
  const [ownOpen, setOwnOpen] = useState(false);
  const open = narrow && (sidebarOpen ?? ownOpen);
  const setOpen = useCallback(
    (next: boolean) => {
      setOwnOpen(next);
      onSidebarOpenChange?.(next);
    },
    [onSidebarOpenChange],
  );
  // Widening the window puts the sidebar back in its column. The drawer is then closed for good,
  // so that narrowing the window again does not open it by itself.
  useEffect(() => {
    const narrowList = window.matchMedia(NARROW_QUERY);
    const closeWhenWide = () => {
      if (!narrowList.matches) setOpen(false);
    };
    narrowList.addEventListener("change", closeWhenWide);
    return () => {
      narrowList.removeEventListener("change", closeWhenWide);
    };
  }, [setOpen]);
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
          pane={
            <aside aria-label={sidebarLabel} className={sidebarSurface}>
              {sidebar}
            </aside>
          }
          // The main area keeps 360px, and the panel its own width beside it.
          className={cx(
            "h-full bg-canvas text-ink [--split-min-content:360px]",
            panel != null && "wide:[--split-min-content:calc(360px+var(--panel-w))]",
          )}
        >
          <div className="grid h-full min-w-0 grid-rows-[auto_minmax(0,1fr)]">
            <header className="flex h-topbar min-w-0 items-center gap-1.5 px-1.5 shell:px-3">
              {narrow && (
                <Drawer.Trigger render={<IconButton icon={PanelLeft} label="Open sidebar" />} />
              )}
              <div className="flex min-w-0 flex-1 items-center gap-1.5">{topBar}</div>
            </header>
            <div className="flex min-h-0 min-w-0 flex-col wide:flex-row">
              <main
                id={mainId}
                tabIndex={-1}
                className="min-h-0 min-w-0 flex-1 overflow-y-auto outline-none"
              >
                {children}
              </main>
              {panel != null && (
                <aside
                  aria-label={panelLabel}
                  className="flex h-[58%] min-h-0 shrink-0 flex-col overflow-hidden rounded-t-lg border-t border-line-strong bg-canvas text-sm wide:h-auto wide:w-panel wide:rounded-none wide:border-t-0 wide:border-l wide:border-line"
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
