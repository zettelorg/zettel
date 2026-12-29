import type { QueryClient } from "@tanstack/react-query";
import { createMemoryHistory } from "@tanstack/react-router";
import { render } from "@testing-library/react";

import { App } from "../App";
import { queryClient } from "../app/query-client";
import { createAppRouter } from "../app/router";
import { whenTestEnds } from "./rest";
import { noteCaught } from "./route-errors";

/** The app's query client, empty, and without the second try that would only slow a test down. */
export function freshQueryClient(): QueryClient {
  queryClient.clear();
  // What is still being asked for when the test ends is dropped, and nothing is kept for the next.
  whenTestEnds(async () => {
    await queryClient.cancelQueries();
    queryClient.clear();
  });
  const defaults = queryClient.getDefaultOptions();
  queryClient.setDefaultOptions({ ...defaults, queries: { ...defaults.queries, retry: false } });
  return queryClient;
}

/**
 * The whole app at a path, against the server that `mockApi` plays:
 *
 *     mockApi({ "GET /api/session": () => signedIn(), … });
 *     renderApp("/w/family/settings/members");
 *     await screen.findByRole("heading", { name: "Members" });
 */
export function renderApp(path: string) {
  const client = freshQueryClient();
  const router = appRouterAt(path);
  return { ...render(<App router={router} />), router, queryClient: client };
}

/**
 * The app's router at a path, in memory. A test never makes that router another way: what its routes catch
 * is noted here, and a screen that crashed fails its test (`route-errors.ts`).
 */
export function appRouterAt(path: string) {
  const router = createAppRouter(createMemoryHistory({ initialEntries: [path] }));
  router.options.defaultOnCatch = noteCaught;
  return router;
}
