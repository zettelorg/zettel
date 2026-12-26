import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  Outlet,
  RouterProvider,
} from "@tanstack/react-router";
import { render, screen, waitFor } from "@testing-library/react";
import { StrictMode } from "react";
import { describe, expect, it } from "vitest";

import { parseText } from "@/api/boundary";

import { linkToken } from "./fragment-token";

const secret = "ab".repeat(32);

/** A page that shows what it read, at `/reset`, in a router of its own. */
function open(path: string, link = linkToken((raw) => parseText("ResetToken", raw))) {
  function Shown() {
    const found = link.useToken();
    if (found.status !== "present") return <p>{found.status}</p>;
    return (
      <p>
        token {found.token} <span>link {found.serial}</span>
      </p>
    );
  }
  const root = createRootRoute({ component: Outlet });
  const page = createRoute({ getParentRoute: () => root, path: "/reset", component: Shown });
  const history = createMemoryHistory({ initialEntries: [path] });
  const router = createRouter({ routeTree: root.addChildren([page]), history });
  const view = render(
    <StrictMode>
      <RouterProvider router={router} />
    </StrictMode>,
  );
  return { ...view, history, link };
}

describe("the token of a link", () => {
  it("is read from the fragment, which then leaves the address", async () => {
    const { history } = open(`/reset#${secret}`);
    expect(await screen.findByText(`token ${secret}`)).toBeInTheDocument();
    await waitFor(() => expect(history.location.href).toBe("/reset"));
    // Still known, although the address no longer says it. The page is drawn twice here, as
    // React's strict mode does with every page while developing.
    expect(screen.getByText(`token ${secret}`)).toBeInTheDocument();
  });

  it("is kept for a page that is drawn anew", async () => {
    const first = open(`/reset#${secret}`);
    await waitFor(() => expect(first.history.location.href).toBe("/reset"));
    first.unmount();

    open("/reset", first.link);
    expect(await screen.findByText(`token ${secret}`)).toBeInTheDocument();
  });

  it("is forgotten when asked to", async () => {
    const first = open(`/reset#${secret}`);
    await waitFor(() => expect(first.history.location.href).toBe("/reset"));
    first.unmount();
    first.link.forget();

    open("/reset", first.link);
    expect(await screen.findByText("absent")).toBeInTheDocument();
  });

  it.each([
    ["too short", "abc123"],
    ["upper case", "AB".repeat(32)],
    ["with something after it", `${secret}&x=1`],
  ])("is malformed when it is %s, and leaves the address all the same", async (_what, fragment) => {
    const { history } = open(`/reset#${fragment}`);
    expect(await screen.findByText("malformed")).toBeInTheDocument();
    await waitFor(() => expect(history.location.href).toBe("/reset"));
    expect(screen.getByText("malformed")).toBeInTheDocument();
  });

  it("is absent from an address without a fragment", async () => {
    open("/reset");
    expect(await screen.findByText("absent")).toBeInTheDocument();
  });

  it("is replaced by the token of another link opened on the same page", async () => {
    const other = "cd".repeat(32);
    const { history } = open(`/reset#${secret}`);
    await waitFor(() => expect(history.location.href).toBe("/reset"));

    expect(screen.getByText("link 1")).toBeInTheDocument();

    history.push(`/reset#${other}`);
    expect(await screen.findByText(`token ${other}`)).toBeInTheDocument();
    await waitFor(() => expect(history.location.href).toBe("/reset"));
    // Told apart without naming either.
    expect(screen.getByText("link 2")).toBeInTheDocument();

    history.push(`/reset#${other}`);
    await waitFor(() => expect(history.location.href).toBe("/reset"));
    expect(screen.getByText("link 2")).toBeInTheDocument();
  });
});
