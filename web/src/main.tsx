import { lazy, StrictMode, Suspense } from "react";
import { createRoot } from "react-dom/client";

import { App } from "./App";
import { createAppRouter } from "./app/router";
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

const container = document.getElementById("root");
if (!container) throw new Error("#root is missing from index.html");

createRoot(container).render(
  <StrictMode>
    {Gallery ? (
      <Suspense>
        <Gallery />
      </Suspense>
    ) : (
      <App router={createAppRouter()} />
    )}
  </StrictMode>,
);
