import { createMemoryHistory, createRootRoute, createRouter } from "@tanstack/react-router";
import { expect, it, vi } from "vitest";

import { setupScrollRestoration } from "./scroll-to-top";

/** The router as it comes: in a test, unlike in a build, with its own way to scroll. */
const withItsOwn = () =>
  createRouter({ routeTree: createRootRoute(), history: createMemoryHistory() });

type Plain = ReturnType<typeof withItsOwn>;

function withOurs(): Plain {
  const router = withItsOwn();
  // Its own has listened since it was made, and is the only one that does.
  expect(router.subscribers.size).toBe(1);
  router.subscribers.clear();
  router._scroll = { n: true };
  setupScrollRestoration(router);
  // It can be asked for again, and listens once.
  setupScrollRestoration(router);
  expect(router.subscribers.size).toBe(1);
  return router;
}

/** What the window is told while somebody goes from screen to screen, and how the router stands then. */
function told(router: Plain, { hash, resets }: { hash: string; resets: boolean }) {
  const scrollTo = vi.spyOn(window, "scrollTo").mockReturnValue(undefined);
  const from = router.latestLocation;
  router._scroll.n = resets;
  router._scroll.h = true;
  for (const toLocation of [{ ...from, pathname: "/a", hash }, from]) {
    router.emit({
      type: "onRendered",
      fromLocation: from,
      toLocation,
      pathChanged: true,
      hrefChanged: true,
      hashChanged: hash !== "",
    });
  }
  const { n, h, r } = router._scroll;
  const calls = scrollTo.mock.calls;
  scrollTo.mockRestore();
  return { calls, scroll: { n, h, r } };
}

it.each([
  { hash: "", resets: true, times: 2 },
  { hash: "", resets: false, times: 1 },
  { hash: "thread-of-nobody", resets: true, times: 1 },
  { hash: "thread-of-nobody", resets: false, times: 1 },
])("moves the window as the router's own does: $hash, $resets", ({ times, ...step }) => {
  const ours = told(withOurs(), step);
  expect(ours).toEqual(told(withItsOwn(), step));
  expect(ours.calls).toHaveLength(times);
});
