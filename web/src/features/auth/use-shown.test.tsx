import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { render, screen, waitFor } from "@testing-library/react";
import { expect, it } from "vitest";

import { deferred } from "@/test/deferred";

import { useShown } from "./use-shown";

it("is over once the address changes, although the next page is still loading", async () => {
  const loaded = deferred();
  let isShown = () => false;
  const root = createRootRoute();
  const here = createRoute({
    getParentRoute: () => root,
    path: "/here",
    component: function Here() {
      isShown = useShown();
      return <p>here</p>;
    },
  });
  const there = createRoute({
    getParentRoute: () => root,
    path: "/there",
    loader: () => loaded.promise,
    component: () => <p>there</p>,
  });
  const router = createRouter({
    routeTree: root.addChildren([here, there]),
    history: createMemoryHistory({ initialEntries: ["/here"] }),
  });
  render(<RouterProvider<typeof router> router={router} />);
  await screen.findByText("here");
  expect(isShown()).toBe(true);

  router.history.push("/there");
  await waitFor(() => expect(router.state.location.pathname).toBe("/there"));
  expect(screen.getByText("here")).toBeInTheDocument();
  expect(isShown()).toBe(false);

  loaded.resolve();
  await screen.findByText("there");
  expect(isShown()).toBe(false);
});
