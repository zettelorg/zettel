import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { lazy, StrictMode, Suspense } from "react";
import { createRoot } from "react-dom/client";

import { App } from "./App";
import "./index.css";
import { shouldRetryQuery } from "./query-retry";
import { startThemeSync } from "./ui/theme";

const queryClient = new QueryClient({
  defaultOptions: {
    queries: { retry: shouldRetryQuery, refetchOnWindowFocus: false },
  },
});

startThemeSync();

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
      <QueryClientProvider client={queryClient}>
        <App />
      </QueryClientProvider>
    )}
  </StrictMode>,
);
