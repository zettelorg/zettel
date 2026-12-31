import { act, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { BUILD } from "@/lib/build";
import { reload } from "@/lib/leave";
import { apiFailure } from "@/test/api-mock";
import { type MockSocket, workspaceSockets } from "@/test/socket-mock";
import { openApp } from "@/test/workspace";

import { forgetVersion } from "./new-version";

vi.mock("@/lib/leave", () => ({ leaveFor: vi.fn(), reload: vi.fn() }));

const unsaved = vi.hoisted(() => ({
  work: { pages: 0, uploads: 0 },
  listeners: new Set<() => void>(),
}));
vi.mock("@/editor", async (original) => ({
  ...(await original<object>()),
  unsavedWork: () => unsaved.work,
  onUnsavedWork: (listener: () => void) => {
    unsaved.listeners.add(listener);
    return () => unsaved.listeners.delete(listener);
  },
}));

const NO_WORK = { pages: 0, uploads: 0 };

beforeEach(() => {
  forgetVersion();
  unsaved.work = NO_WORK;
  vi.mocked(reload).mockReset();
});

const TITLE = "Zettel was updated";

/** A tab in a workspace. `server.ui` is the app that the server has, and at first that is the one of the tab. */
async function open(ui: string | null = BUILD) {
  const server: { ui: string | null } = { ui };
  const { api, sockets, user } = await openApp({
    pages: [],
    more: {
      "GET /api/info": () =>
        server.ui === "down"
          ? apiFailure("unavailable")
          : {
              name: "zettel",
              version: "0.0.0-dev",
              ui: server.ui,
              link_previews: "on",
              embeds: "on",
            },
    },
  });
  const asked = () => api.calls("GET /api/info").length;
  const last = (): MockSocket | undefined => workspaceSockets(sockets).at(-1);
  const connect = () =>
    act(() => {
      last()?.accept();
      last()?.deliver({ type: "ready" });
    });
  await waitFor(() => expect(asked()).toBe(1));
  /** The connection is gone, and there again, as when the server is started anew. */
  const restart = async (ui: string) => {
    server.ui = ui;
    const [connections, questions] = [workspaceSockets(sockets).length, asked()];
    act(() => last()?.drop(1006));
    // Whoever is back online does not wait for the next try.
    await waitFor(() => {
      window.dispatchEvent(new Event("online"));
      expect(workspaceSockets(sockets).length).toBe(connections + 1);
    });
    connect();
    await waitFor(() => expect(asked()).toBe(questions + 1));
  };
  return { restart, user };
}

describe("a tab that stays open while the server is updated", () => {
  it("offers to reload, and does so only for a press", async () => {
    const { restart, user } = await open();
    await restart("two");
    expect(await screen.findByText(TITLE)).toBeInTheDocument();
    expect(reload).not.toHaveBeenCalled();
    await user.click(await screen.findByRole("button", { name: "Reload" }));
    expect(reload).toHaveBeenCalledOnce();
  });

  it("offers it to a tab that comes to a workspace only after the update", async () => {
    await open("two");
    expect(await screen.findByText(TITLE)).toBeInTheDocument();
  });

  it("says nothing for a server without an app, as while one develops", async () => {
    await open(null);
    expect(screen.queryByText(TITLE)).not.toBeInTheDocument();
  });

  it("says nothing when the same app is back, or none answers", async () => {
    const { restart } = await open();
    await restart(BUILD);
    await restart("down");
    expect(screen.queryByText(TITLE)).not.toBeInTheDocument();
  });

  it("offers it once for each app, and takes it back with the app", async () => {
    const { restart, user } = await open();
    await restart("two");
    await screen.findByText(TITLE);
    // The button is exposed once the pointer or focus is on the toasts.
    await user.hover(screen.getByText(TITLE));
    await user.click(await screen.findByRole("button", { name: "Dismiss" }));
    await waitFor(() => expect(screen.queryByText(TITLE)).not.toBeInTheDocument());
    await restart("two");
    expect(screen.queryByText(TITLE)).not.toBeInTheDocument();
    await restart("three");
    await screen.findByText(TITLE);
    await restart(BUILD);
    await waitFor(() => expect(screen.queryByText(TITLE)).not.toBeInTheDocument());
  });

  it("offers it again to whoever stayed because something was unsaved", async () => {
    const { restart, user } = await open();
    await restart("two");
    await user.click(await screen.findByRole("button", { name: "Reload" }));
    // The browser asked, and they stayed: this tab goes on.
    await waitFor(() => expect(screen.queryByText(TITLE)).not.toBeInTheDocument());
    act(() => {
      for (const tell of unsaved.listeners) tell();
    });
    expect(await screen.findByText(TITLE)).toBeInTheDocument();
  });

  it("waits until nothing is unsaved", async () => {
    const { restart } = await open();
    unsaved.work = { pages: 1, uploads: 0 };
    await restart("two");
    expect(screen.queryByText(TITLE)).not.toBeInTheDocument();
    unsaved.work = NO_WORK;
    act(() => {
      for (const tell of unsaved.listeners) tell();
    });
    expect(await screen.findByText(TITLE)).toBeInTheDocument();
  });
});
