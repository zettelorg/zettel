import { createRouter, type RouterHistory } from "@tanstack/react-router";

import { routeTree } from "./routes";
import { ErrorScreen, NotFoundScreen, PendingScreen } from "./screens";

/** The app's router. Tests give it a history in memory; without one it uses the address bar. */
export function createAppRouter(history?: RouterHistory) {
  const router = createRouter({
    routeTree,
    ...(history && { history }),
    // A screen sees only the search parameters its route has checked.
    search: { strict: true },
    // Hovering or focusing a link loads the code of its screen.
    defaultPreload: "intent",
    defaultPendingMs: 200,
    defaultPendingComponent: PendingScreen,
    defaultErrorComponent: ErrorScreen,
    defaultNotFoundComponent: NotFoundScreen,
  });
  // The default is for an address no route matches. `throw notFound()` in a component reaches only
  // the route that rendered it, so each route needs the screen as its own.
  for (const { options } of Object.values(router.routesById)) {
    options.notFoundComponent ??= NotFoundScreen;
  }
  return router;
}

export type AppRouter = ReturnType<typeof createAppRouter>;

declare module "@tanstack/react-router" {
  interface Register {
    router: AppRouter;
  }
}
