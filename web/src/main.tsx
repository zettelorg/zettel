import { lazy, StrictMode, Suspense } from "react";
import { createRoot } from "react-dom/client";

import { App } from "./App";
import { createAppRouter } from "./app/router";
import { isVisit, VisitorApp } from "./features/visitor";
import "./index.css";
import { keepInstallOffer } from "./lib/install-offer";
import { startThemeSync } from "./ui/theme";

startThemeSync();
keepInstallOffer();

/**
 * The primitives gallery, at /__gallery while Vite serves the app. `import.meta.env.DEV` is the
 * constant `false` in a production build, which then holds neither this branch nor the page.
 */
const Gallery =
  import.meta.env.DEV && window.location.pathname.startsWith("/__gallery")
    ? lazy(async () => ({ default: (await import("./gallery/Gallery")).Gallery }))
    : null;

/**
 * In the place of the app, for an address that is not the app's: the gallery, or the pages of a
 * public link. Whoever opens such a link has no account, so the app is not started for them: no
 * router, no session, no socket and no cache on the disk.
 */
const Instead = Gallery ?? (isVisit(window.location.pathname) ? VisitorApp : null);

const container = document.getElementById("root");
if (!container) throw new Error("#root is missing from index.html");

createRoot(container).render(
  <StrictMode>
    {Instead ? (
      <Suspense>
        <Instead />
      </Suspense>
    ) : (
      <App router={createAppRouter()} />
    )}
  </StrictMode>,
);
