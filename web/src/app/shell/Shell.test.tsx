import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import type { NewWorkspaces } from "@/api/types";
import { leaveFor } from "@/lib/leave";
import { NARROW_QUERY } from "@/lib/useMediaQuery";
import { apiFailure, mockApi } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { setMediaQuery } from "@/test/dom";
import { testId, testSlug } from "@/test/ids";
import { aPerson, aWorkspace, signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";
import { emptySettings } from "@/test/settings";
import { emptySharing } from "@/test/sharing";
import { passwordOnly } from "@/test/sign-in";
import { mockSockets } from "@/test/socket-mock";

vi.mock("@/lib/leave", () => ({ leaveFor: vi.fn(), reload: vi.fn() }));

const work = aWorkspace({ id: testId("WorkspaceId", 2), name: "Work", slug: testSlug("work") });
const inBoth = (admin = false, right: NewWorkspaces = { state: "allowed" }) => ({
  ...emptySettings,
  ...emptySharing,
  "GET /api/auth/methods": passwordOnly,
  "GET /api/session": () =>
    signedIn({
      workspaces: [aWorkspace(), work],
      instance_role: admin ? "admin" : "user",
      new_workspaces: right,
    }),
});

async function open(path = "/w/family", admin = false, right?: NewWorkspaces) {
  const api = mockApi(inBoth(admin, right));
  const app = renderApp(path);
  // Not "main": the loading screen has one too, before the shell is there.
  await screen.findByRole("link", { name: "Skip to content" });
  return { ...app, api, user: userEvent.setup() };
}

const main = () => within(screen.getByRole("main"));
const sidebar = () => within(screen.getByRole("complementary", { name: "Workspace" }));

function focused(): HTMLElement {
  const element = document.activeElement;
  if (!(element instanceof HTMLElement)) throw new Error("nothing has focus");
  return element;
}

describe("the shell around a workspace", () => {
  it("draws the screen in the main area, between the sidebar and the top bar", async () => {
    await open();
    expect(await main().findByRole("heading", { level: 1, name: "Family" })).toBeInTheDocument();
    expect(screen.getByRole("banner")).toBeInTheDocument();
    expect(sidebar().getByRole("link", { name: "Home" })).toHaveAttribute("aria-current", "page");
    expect(sidebar().getByRole("link", { name: "Trash" })).toHaveAttribute(
      "href",
      "/w/family/trash",
    );
    expect(sidebar().getByRole("link", { name: "Settings and members" })).toHaveAttribute(
      "href",
      "/w/family/settings",
    );
    expect(screen.getByRole("link", { name: "Skip to content" })).toBeInTheDocument();
  });

  it("calls the settings what a guest finds there", async () => {
    mockApi({
      "GET /api/session": () => signedIn({ workspaces: [aWorkspace({ role: "guest" })] }),
    });
    renderApp("/w/family");
    expect(await screen.findByRole("link", { name: "Settings" })).toBeInTheDocument();
    expect(screen.queryByRole("link", { name: "Settings and members" })).not.toBeInTheDocument();
  });

  it("puts 'not found' in the main area for a page that is not in the workspace", async () => {
    await open("/w/family/nope");
    expect(await main().findByRole("heading", { level: 1, name: "Not found" })).toBeInTheDocument();
    expect(sidebar().getByRole("link", { name: "Home" })).toBeInTheDocument();
  });

  it("shows 'not found' for a workspace the person is not in, and the way back", async () => {
    await open("/w/elsewhere");
    expect(await main().findByRole("heading", { level: 1, name: "Not found" })).toBeInTheDocument();
    expect(main().getByText(/does not exist, or you may not see it/)).toBeInTheDocument();
    // The sidebar of a workspace they are in, with nothing marked as open.
    const home = sidebar().getByRole("link", { name: "Home" });
    expect(home).toHaveAttribute("href", "/w/family");
    expect(home).not.toHaveAttribute("aria-current");
  });
});

describe("the workspace switcher", () => {
  it("lists the person's workspaces and no other, with the one that is open marked", async () => {
    const { user } = await open("/w/family", false, { state: "only_admins" });
    await user.click(await sidebar().findByRole("button", { name: /^Family/ }));
    const menu = within(await screen.findByRole("menu"));
    expect(menu.getAllByRole("menuitem")).toHaveLength(2);
    expect(menu.getByRole("menuitem", { name: "Family" })).toHaveAttribute("aria-current", "page");
    expect(menu.getByRole("menuitem", { name: "Work" })).not.toHaveAttribute("aria-current");
    expect(menu.queryByText(/New workspace/)).not.toBeInTheDocument();
  });

  it("opens another workspace", async () => {
    const { user, router } = await open();
    await user.click(await sidebar().findByRole("button", { name: /^Family/ }));
    await user.click(await screen.findByRole("menuitem", { name: "Work" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/w/work"));
    expect(await main().findByRole("heading", { level: 1, name: "Work" })).toBeInTheDocument();
    expect(sidebar().getByRole("button", { name: /^Work/ })).toBeInTheDocument();
  });

  it("says why nobody can make another one who has made as many as they may, and asks if that is still so", async () => {
    const { api, user } = await open("/w/family", false, { state: "limit_reached", limit: 3 });
    await user.click(await sidebar().findByRole("button", { name: /^Family/ }));
    const item = await screen.findByRole("menuitem", { name: /^New workspace…/ });
    expect(item).toHaveAttribute("aria-disabled", "true");
    expect(item).toHaveTextContent(
      "You have made 3, as many as one person can have. Delete one first, or ask an admin of this server.",
    );
    await user.click(item);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();

    api.mock({
      "GET /api/session": () => signedIn({ workspaces: [aWorkspace(), work] }),
    });
    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("menu")).not.toBeInTheDocument());
    await user.click(sidebar().getByRole("button", { name: /^Family/ }));
    await user.click(await screen.findByRole("menuitem", { name: "New workspace…" }));
    expect(await screen.findByRole("dialog", { name: "New workspace" })).toBeInTheDocument();
  });

  it("lets whoever may make a workspace, and opens it", async () => {
    const garden = aWorkspace({
      id: testId("WorkspaceId", 3),
      name: "Garden",
      slug: testSlug("garden"),
      role: "owner",
    });
    const { api, user, router } = await open();
    api.mock({
      "POST /api/workspaces": () => garden,
      // Asked once it is open, for whether there may be another one.
      "GET /api/session": () => signedIn({ workspaces: [aWorkspace(), garden, work] }),
    });
    await user.click(await sidebar().findByRole("button", { name: /^Family/ }));
    await user.click(await screen.findByRole("menuitem", { name: "New workspace…" }));

    const dialog = within(await screen.findByRole("dialog", { name: "New workspace" }));
    await user.type(dialog.getByLabelText("Name"), "Garden");
    await user.click(dialog.getByRole("button", { name: "Create workspace" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/w/garden"));
    // What is behind a dialog cannot be reached until the dialog has closed.
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());

    await user.click(await sidebar().findByRole("button", { name: /^Garden/ }));
    const menu = within(await screen.findByRole("menu"));
    const items = menu.getAllByRole("menuitem");
    expect(items).toHaveLength(4);
    for (const [index, name] of ["Family", "Garden", "Work", "New workspace…"].entries()) {
      expect(items[index]).toHaveAccessibleName(name);
    }
  });
});

describe("a new workspace that somebody gave up on while the server was answering", () => {
  it("is theirs all the same, and takes them nowhere", async () => {
    const answer = deferred();
    const garden = aWorkspace({
      id: testId("WorkspaceId", 3),
      name: "Garden",
      slug: testSlug("garden"),
    });
    const { api, user, router } = await open("/w/family", true);
    api.mock({
      "POST /api/workspaces": async () => {
        await answer.promise;
        return garden;
      },
      "GET /api/session": () => signedIn({ workspaces: [aWorkspace(), garden, work] }),
    });
    await user.click(await sidebar().findByRole("button", { name: /^Family/ }));
    await user.click(await screen.findByRole("menuitem", { name: "New workspace…" }));
    const dialog = within(await screen.findByRole("dialog", { name: "New workspace" }));
    await user.type(dialog.getByLabelText("Name"), "Garden");
    await user.click(dialog.getByRole("button", { name: "Create workspace" }));
    await waitFor(() => expect(api.calls("POST /api/workspaces")).toHaveLength(1));
    await user.click(dialog.getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());

    await act(async () => {
      answer.resolve();
      await answer.promise;
    });
    await user.click(sidebar().getByRole("button", { name: /^Family/ }));
    expect(await screen.findByRole("menuitem", { name: "Garden" })).toBeInTheDocument();
    expect(router.state.location.pathname).toBe("/w/family");
  });
});

describe("the account menu", () => {
  const openMenu = async (admin = false) => {
    const app = await open("/w/family", admin);
    await app.user.click(await screen.findByRole("button", { name: "Account: Ana" }));
    return { ...app, menu: within(await screen.findByRole("menu")) };
  };

  it("says who is signed in, and leads to profile and security", async () => {
    const { menu, user, router } = await openMenu();
    expect(menu.getByText("ana@example.org")).toBeInTheDocument();
    expect(menu.getByRole("menuitem", { name: "Profile" })).toHaveAttribute(
      "href",
      "/account/profile",
    );
    expect(menu.getByRole("menuitem", { name: "Security" })).toHaveAttribute(
      "href",
      "/account/security",
    );
    expect(menu.queryByRole("menuitem", { name: "Server admin" })).not.toBeInTheDocument();

    await user.click(menu.getByRole("menuitem", { name: "Security" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/account/security"));
  });

  it("leads an admin of the server to its users", async () => {
    const { menu } = await openMenu(true);
    expect(menu.getByRole("menuitem", { name: "Server admin" })).toHaveAttribute(
      "href",
      "/admin/users",
    );
  });

  it("changes the theme at once, and shows which one is chosen", async () => {
    const { menu, user } = await openMenu();
    expect(menu.getByRole("menuitemcheckbox", { name: "System" })).toBeChecked();
    await user.click(menu.getByRole("menuitemcheckbox", { name: "Dark" }));
    expect(document.documentElement).toHaveAttribute("data-theme", "dark");
    expect(menu.getByRole("menuitemcheckbox", { name: "Dark" })).toBeChecked();
    expect(menu.getByRole("menuitemcheckbox", { name: "System" })).not.toBeChecked();

    // Choosing the chosen one again changes nothing: one of the three always holds.
    await user.click(menu.getByRole("menuitemcheckbox", { name: "Dark" }));
    expect(menu.getByRole("menuitemcheckbox", { name: "Dark" })).toBeChecked();
  });

  it("signs out", async () => {
    const { api, menu, user } = await openMenu();
    api.mock({ "POST /api/auth/logout": () => null });
    await user.click(menu.getByRole("menuitem", { name: "Sign out" }));
    await waitFor(() => expect(leaveFor).toHaveBeenCalledWith("/login?signed_out"));
  });
});

describe("the shell around account and server pages", () => {
  it("keeps the sidebar of the workspace that was used last", async () => {
    const { router } = await open("/w/work");
    await main().findByRole("heading", { level: 1, name: "Work" });
    await act(() => router.navigate({ to: "/account/profile" }));

    expect(await main().findByRole("heading", { level: 1, name: "Profile" })).toBeInTheDocument();
    expect(sidebar().getByRole("button", { name: /^Work/ })).toBeInTheDocument();
    const home = sidebar().getByRole("link", { name: "Home" });
    expect(home).toHaveAttribute("href", "/w/work");
    expect(home).not.toHaveAttribute("aria-current");
  });

  it("is there for the server's pages too", async () => {
    await open("/admin/users", true);
    expect(await main().findByRole("heading", { level: 1, name: "Users" })).toBeInTheDocument();
    expect(sidebar().getByRole("link", { name: "Home" })).toHaveAttribute("href", "/w/family");
  });

  it("leads someone who is in no workspace to the page that says how to get into one", async () => {
    mockApi({ "GET /api/session": () => signedIn({ workspaces: [] }), ...emptySettings });
    renderApp("/account/security");
    expect(await screen.findByRole("heading", { level: 1, name: "Security" })).toBeInTheDocument();
    expect(sidebar().getByRole("link", { name: "No workspace yet" })).toHaveAttribute(
      "href",
      "/no-workspace",
    );
  });
});

describe("on a narrow screen", () => {
  const openNarrow = async (admin = false) => {
    setMediaQuery(NARROW_QUERY, true);
    const app = await open("/w/family", admin);
    await main().findByRole("heading", { level: 1, name: "Family" });
    return app;
  };

  it("keeps the sidebar in a drawer that holds focus and closes with Escape", async () => {
    const { user } = await openNarrow();
    expect(screen.queryByRole("link", { name: "Trash" })).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Open sidebar" }));
    const drawer = await screen.findByRole("dialog", { name: "Workspace" });
    expect(within(drawer).getByRole("link", { name: "Trash" })).toBeInTheDocument();
    // Everything else is out of reach while it is open.
    await waitFor(() => expect(drawer).toContainElement(focused()));
    for (let step = 0; step < 12; step += 1) {
      await user.tab();
      expect(drawer).toContainElement(focused());
    }

    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });

  it("closes the drawer when a link in it leads somewhere", async () => {
    // The trash, where the link leads, listens to the workspace.
    mockSockets();
    const { user, router } = await openNarrow();
    await user.click(screen.getByRole("button", { name: "Open sidebar" }));
    const drawer = await screen.findByRole("dialog", { name: "Workspace" });
    await user.click(within(drawer).getByRole("link", { name: "Trash" }));

    await waitFor(() => expect(router.state.location.pathname).toBe("/w/family/trash"));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });

  it("keeps the drawer open when nothing but the data behind the page is asked for again", async () => {
    const { user, router } = await openNarrow();
    await user.click(screen.getByRole("button", { name: "Open sidebar" }));
    await screen.findByRole("dialog", { name: "Workspace" });
    await act(() => router.invalidate());
    expect(screen.getByRole("dialog", { name: "Workspace" })).toBeInTheDocument();
  });

  const startWorkspace = async () => {
    const app = await openNarrow(true);
    app.api.mock({ "POST /api/workspaces": () => apiFailure("unauthenticated") });
    await app.user.click(screen.getByRole("button", { name: "Open sidebar" }));
    await app.user.click(await screen.findByRole("button", { name: /^Family/ }));
    await app.user.click(await screen.findByRole("menuitem", { name: "New workspace…" }));
    await app.user.type(await screen.findByLabelText("Name"), "Garden");
    return app;
  };

  it("keeps the dialog for a new workspace, with its text, through signing in again", async () => {
    const { api, user } = await startWorkspace();
    await user.click(screen.getByRole("button", { name: "Create workspace" }));
    const prompt = within(await screen.findByRole("dialog", { name: "Sign in again" }));
    api.mock({
      "POST /api/auth/login": () =>
        aPerson({ workspaces: [aWorkspace(), work], instance_role: "admin" }),
    });
    await user.type(await prompt.findByLabelText("Password"), "correct horse{Enter}");
    await waitFor(() =>
      expect(screen.queryByRole("dialog", { name: "Sign in again" })).not.toBeInTheDocument(),
    );
    expect(screen.getByRole("dialog", { name: "New workspace" })).toBeInTheDocument();
    expect(screen.getByLabelText("Name")).toHaveValue("Garden");
  });

  it("keeps that dialog when the window gets wide and the drawer becomes a column", async () => {
    await startWorkspace();
    act(() => setMediaQuery(NARROW_QUERY, false));
    // Behind the dialog, and so out of reach.
    await screen.findByRole("complementary", { name: "Workspace", hidden: true });
    expect(screen.getByRole("dialog", { name: "New workspace" })).toBeInTheDocument();
    expect(screen.getByLabelText("Name")).toHaveValue("Garden");
  });

  it("names the workspace in the top bar, where the sidebar would", async () => {
    await openNarrow();
    expect(within(screen.getByRole("banner")).getByText("Family")).toBeInTheDocument();
  });
});
