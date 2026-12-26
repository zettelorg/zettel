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
import { afterEach, describe, expect, it } from "vitest";

import { parseText } from "@/api/boundary";
import { takeLinkFragment } from "@/lib/link-fragment";

import { linkToken } from "./fragment-token";

const secret = "ab".repeat(32);
const link = linkToken("/reset", (raw) => parseText("ResetToken", raw));

afterEach(() => {
  link.forget();
});

/** A page that shows what it read, at `/reset`, in a router of its own. */
function open(path: string) {
  function Shown() {
    const found = link.useToken();
    if (found.status === "absent") return <p>absent</p>;
    return (
      <p>
        {found.status === "present" ? `token ${found.token}` : "malformed"}{" "}
        <span>link {found.serial}</span>
      </p>
    );
  }
  const root = createRootRoute({
    beforeLoad: ({ location }) => takeLinkFragment(location),
    component: Outlet,
  });
  const page = createRoute({ getParentRoute: () => root, path: "/reset", component: Shown });
  const other = createRoute({ getParentRoute: () => root, path: "/w", component: Shown });
  const history = createMemoryHistory({ initialEntries: [path] });
  const router = createRouter({ routeTree: root.addChildren([page, other]), history });
  const view = render(
    <StrictMode>
      <RouterProvider router={router} />
    </StrictMode>,
  );
  return { ...view, history };
}

const serialShown = () => screen.getByText(/^link \d+$/).textContent;

describe("the token of a link", () => {
  it("is read from the fragment, which leaves the address and the history", async () => {
    const { history } = open(`/reset#${secret}`);
    expect(await screen.findByText(`token ${secret}`)).toBeInTheDocument();
    expect(history.location.href).toBe("/reset");
    // Replaced, not followed: Back does not bring the secret back.
    expect(history.length).toBe(1);
  });

  it("is kept for a page that is drawn anew", async () => {
    const first = open(`/reset#${secret}`);
    await screen.findByText(`token ${secret}`);
    first.unmount();

    open("/reset");
    expect(await screen.findByText(`token ${secret}`)).toBeInTheDocument();
  });

  it("is forgotten when asked to, at once", async () => {
    open(`/reset#${secret}`);
    await screen.findByText(`token ${secret}`);
    link.forget();
    expect(await screen.findByText("absent")).toBeInTheDocument();
  });

  it.each([
    ["too short", "abc123"],
    ["upper case", "AB".repeat(32)],
    ["with something after it", `${secret}&x=1`],
  ])("is malformed when it is %s, and leaves the address all the same", async (_what, fragment) => {
    const { history } = open(`/reset#${fragment}`);
    expect(await screen.findByText("malformed")).toBeInTheDocument();
    expect(history.location.href).toBe("/reset");
  });

  it("is absent from an address without a fragment", async () => {
    open("/reset");
    expect(await screen.findByText("absent")).toBeInTheDocument();
  });

  it("is replaced by the token of another link opened on the same page, as a new link", async () => {
    const other = "cd".repeat(32);
    const { history } = open(`/reset#${secret}`);
    await screen.findByText(`token ${secret}`);
    const first = serialShown();

    history.push(`/reset#${other}`);
    expect(await screen.findByText(`token ${other}`)).toBeInTheDocument();
    await waitFor(() => expect(history.location.href).toBe("/reset"));
    const second = serialShown();
    expect(second).not.toBe(first);

    // The same link again is the same link.
    history.push(`/reset#${other}`);
    await waitFor(() => expect(history.location.href).toBe("/reset"));
    expect(serialShown()).toBe(second);
  });

  it("stays in the address of a page that takes no link", async () => {
    const { history } = open(`/w#${secret}`);
    await screen.findByText("absent");
    expect(history.location.href).toBe(`/w#${secret}`);
  });
});
