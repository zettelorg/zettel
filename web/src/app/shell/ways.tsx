import { useRouter } from "@tanstack/react-router";
import { ArrowLeft, ArrowRight } from "lucide-react";
import { useCallback, useEffect, useSyncExternalStore } from "react";

import { INSTALLED_QUERY } from "@/lib/installed";
import { useMediaQuery } from "@/lib/useMediaQuery";
import { cx, IconButton, useAppShell } from "@/ui";

import { rememberPlace } from "../landing";

/** The browser's own account of this window's history, where it gives one. */
const browserHistory = () => ("navigation" in window ? window.navigation : null);

/**
 * Whether there is a screen to go back to, and one to go forward to. A browser that does not say
 * leaves the way forward open: asking for it when there is none does nothing.
 */
function useWays() {
  const { history } = useRouter();
  const subscribe = useCallback((notify: () => void) => history.subscribe(notify), [history]);
  const back = useSyncExternalStore(
    subscribe,
    () => browserHistory()?.canGoBack ?? history.canGoBack(),
  );
  const forward = useSyncExternalStore(subscribe, () => browserHistory()?.canGoForward ?? true);
  return { history, back, forward };
}

/** Where the pair can stand. */
type Place = "top bar" | "sidebar";

function Ways({ place }: { place: Place }) {
  const { history, back, forward } = useWays();
  const { closeSidebar } = useAppShell();
  return (
    <div className={cx("flex shrink-0 items-center", place === "sidebar" && "mb-1")}>
      <IconButton
        icon={ArrowLeft}
        label="Back"
        disabled={!back}
        onClick={() => {
          history.back();
          closeSidebar();
        }}
      />
      <IconButton
        icon={ArrowRight}
        label="Forward"
        disabled={!forward}
        onClick={() => {
          history.forward();
          closeSidebar();
        }}
      />
    </div>
  );
}

/**
 * Back and forward, in the installed app only: its window has none of the browser's buttons, and
 * in a browser these would be a second pair. They stand at the start of the top bar. Where the
 * sidebar is a drawer that bar has no room left, and they are the first thing in the drawer.
 */
export function HistoryButtons({ place }: { place: Place }) {
  const installed = useMediaQuery(INSTALLED_QUERY);
  const here = useAppShell().sidebarIsDrawer === (place === "sidebar");
  return installed && here ? <Ways place={place} /> : null;
}

/**
 * Notes each screen of the shell as the place to open the installed app at the next time. Kept
 * with what else this browser remembers of the person, so signing out forgets it.
 */
export function usePlaceKept(): void {
  const router = useRouter();
  useEffect(() => {
    rememberPlace(router.state.location.href);
    return router.subscribe("onResolved", ({ toLocation }) => {
      rememberPlace(toLocation.href);
    });
  }, [router]);
}
