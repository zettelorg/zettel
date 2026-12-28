import { QueryClientProvider } from "@tanstack/react-query";
import { useEffect, useState } from "react";

import { hrefOf, visitOf, type Visit } from "./address";
import { Gone, NoPage } from "./notices";
import { Reading } from "./page";
import { visitorClient } from "./queries";

/** Whether a click asks for nothing but to go where the link leads: no new tab, no download. */
const isPlain = (event: MouseEvent): boolean =>
  event.button === 0 &&
  !event.defaultPrevented &&
  !(event.metaKey || event.ctrlKey || event.shiftKey || event.altKey);

/** The link that was clicked, if the browser would open it in this tab. */
function linkOf(event: MouseEvent): HTMLAnchorElement | null {
  const link = event.target instanceof Element ? event.target.closest("a") : null;
  return link?.target === "" && !link.hasAttribute("download") ? link : null;
}

/**
 * The address of a link that was clicked, if it is another page of the same public link and the
 * click asks for nothing but to go there. Everything else is the browser's: another site, a file,
 * a new tab.
 */
function sameLink(event: MouseEvent, visit: Visit): string | null {
  const link = isPlain(event) ? linkOf(event) : null;
  if (link === null || visit.is === "no_link") return null;
  const to = new URL(link.href);
  const next = visitOf(to.pathname);
  const here = to.origin === window.location.origin && to.search === "" && to.hash === "";
  return here && next.is === "page" && next.secret === visit.secret
    ? hrefOf(next.secret, next.page)
    : null;
}

/**
 * Where the visitor is. A link to another page of the same public link is followed in place,
 * without loading anything anew; the links in a text are plain links, so the click is heard on
 * the document. Back and forward lead through the pages that were read.
 */
function usePlace(): { visit: Visit; arrived: boolean } {
  const [place, setPlace] = useState(() => ({ pathname: window.location.pathname, moves: 0 }));
  useEffect(() => {
    const moved = () =>
      setPlace(({ moves }) => ({ pathname: window.location.pathname, moves: moves + 1 }));
    const clicked = (event: MouseEvent) => {
      const href = sameLink(event, visitOf(window.location.pathname));
      if (href === null) return;
      event.preventDefault();
      window.history.pushState(null, "", href);
      window.scrollTo(0, 0);
      moved();
    };
    window.addEventListener("popstate", moved);
    document.addEventListener("click", clicked);
    return () => {
      window.removeEventListener("popstate", moved);
      document.removeEventListener("click", clicked);
    };
  }, []);
  return { visit: visitOf(place.pathname), arrived: place.moves > 0 };
}

function Screen({ visit, arrived }: { visit: Visit; arrived: boolean }) {
  switch (visit.is) {
    case "no_link":
      return <Gone />;
    case "no_page":
      return <NoPage secret={visit.secret} />;
    case "page":
      // Another page starts anew: nothing of the last one is about it.
      return (
        <Reading
          key={visit.page ?? "first"}
          secret={visit.secret}
          page={visit.page}
          arrived={arrived}
        />
      );
  }
}

/**
 * Everything that is drawn for an address under `/shared/`. It stands in the place of the app,
 * with a cache of its own that lives in memory only. Search engines are told to stay away by the
 * server's headers, and here once more.
 */
export function VisitorApp() {
  const [client] = useState(visitorClient);
  const { visit, arrived } = usePlace();
  return (
    <QueryClientProvider client={client}>
      <meta name="robots" content="noindex, nofollow" />
      <div className="flex min-h-full flex-col bg-canvas text-ink">
        <Screen visit={visit} arrived={arrived} />
      </div>
    </QueryClientProvider>
  );
}
