import { act, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { keys } from "./api/keys";
import { completeSignIn, signOut } from "./app/session";
import { signInPrompt } from "./app/sign-in-prompt";
import { leaveFor } from "./lib/leave";
import { apiFailure, mockApi, type MockHandlers } from "./test/api-mock";
import { testId, testSlug } from "./test/ids";
import { aPerson, aWorkspace, signedIn } from "./test/people";
import { renderApp } from "./test/render-app";

vi.mock("./lib/leave", () => ({ leaveFor: vi.fn() }));

const anonymous = () => ({ state: "anonymous" }) as const;

const W = "/api/workspaces/{workspace_id}";
const noEntries = () => ({ entries: [], next: null });

/** What the settings screens ask for when they open, answered with nothing. */
const emptyLists: MockHandlers = {
  [`GET ${W}/members`]: () => [],
  [`GET ${W}/groups`]: () => [],
  [`GET ${W}/invites`]: () => [],
  [`GET ${W}/tokens`]: () => [],
  [`GET ${W}/audit`]: noEntries,
  "GET /api/me/sessions": () => [],
  "GET /api/me/sign-in": () => ({ password: "set", providers: [] }),
  "GET /api/auth/methods": () => ({
    password: "everyone",
    new_accounts: "invited",
    providers: [],
    redirect_to: null,
  }),
  "GET /api/admin/users": () => [],
  "GET /api/admin/audit": noEntries,
};
const missing = /does not exist, or you may not see it/;

describe("where a path leads", () => {
  it.each([
    ["/setup", "Set up Zettel"],
    ["/login", "Sign in"],
    ["/reset", "Choose a new password"],
    ["/invite", "Join a workspace"],
    ["/connect", "Connect your account"],
  ])("%s is open to anyone", async (path, text) => {
    mockApi({ "GET /api/session": anonymous });
    const { router } = renderApp(path);
    expect(await screen.findByText(text)).toBeInTheDocument();
    expect(router.state.location.pathname).toBe(path);
  });

  it.each([
    ["/w/family/settings/general", "General"],
    ["/w/family/settings/members", "Members"],
    ["/w/family/settings/groups", "Groups"],
    ["/w/family/settings/invites", "Invites"],
    ["/w/family/settings/tokens", "API tokens"],
    ["/w/family/settings/audit", "Audit log"],
    ["/account/profile", "Profile"],
    ["/account/security", "Security"],
    ["/admin/users", "Users"],
    ["/admin/audit", "Server audit log"],
    ["/admin/sso", "Single sign-on"],
  ])("%s is a screen of its own", async (path, text) => {
    mockApi({
      "GET /api/session": () =>
        signedIn({ instance_role: "admin", workspaces: [aWorkspace({ role: "owner" })] }),
      ...emptyLists,
    });
    renderApp(path);
    expect(await screen.findByRole("heading", { name: text, level: 1 })).toBeInTheDocument();
  });

  it("/ leads to a workspace, or to the page for someone who has none", async () => {
    const api = mockApi({ "GET /api/session": () => signedIn() });
    const first = renderApp("/");
    await waitFor(() => expect(first.router.state.location.pathname).toBe("/w/family"));
    first.unmount();

    api.mock({ "GET /api/session": () => signedIn({ workspaces: [] }) });
    const second = renderApp("/");
    expect(await screen.findByText("You are in no workspace yet")).toBeInTheDocument();
    expect(second.router.state.location.pathname).toBe("/no-workspace");
  });

  it("/ leads to the workspace that was used last", async () => {
    const work = aWorkspace({ id: testId("WorkspaceId", 2), name: "Work", slug: testSlug("work") });
    mockApi({ "GET /api/session": () => signedIn({ workspaces: [aWorkspace(), work] }) });
    const first = renderApp("/w/work");
    expect(await screen.findByRole("heading", { name: "Work" })).toBeInTheDocument();
    first.unmount();

    const { router } = renderApp("/");
    await waitFor(() => expect(router.state.location.pathname).toBe("/w/work"));
  });

  it("sends everyone to /setup until the server is claimed", async () => {
    mockApi({ "GET /api/session": () => ({ state: "setup_required" }) });
    for (const path of ["/", "/login", "/w/family"]) {
      const { router, unmount } = renderApp(path);
      await waitFor(() => expect(router.state.location.pathname).toBe("/setup"));
      unmount();
    }
  });

  it("sends someone signed out to /login, and back to where they were going", async () => {
    const api = mockApi({ "GET /api/session": anonymous });
    const { router } = renderApp("/w/family/settings/members");
    expect(await screen.findByText("Sign in")).toBeInTheDocument();
    expect(router.state.location.pathname).toBe("/login");
    expect(router.state.location.search).toEqual({ next: "/w/family/settings/members" });

    api.mock({ "GET /api/session": () => signedIn(), ...emptyLists });
    renderApp(router.state.location.href);
    expect(await screen.findByRole("heading", { name: "Members" })).toBeInTheDocument();
  });

  // A provider that is asked by itself would sign the person straight in again.
  it("keeps saying that this tab was signed out, as on the way Back, until someone signs in", async () => {
    mockApi({ "GET /api/session": anonymous, "POST /api/auth/logout": () => null });
    await signOut();
    const { router, unmount } = renderApp("/w/family");
    await waitFor(() =>
      expect(router.state.location.search).toEqual({ next: "/w/family", signed_out: true }),
    );
    await completeSignIn(aPerson());
    unmount();
    const later = renderApp("/w/family");
    await waitFor(() => expect(later.router.state.location.search).toEqual({ next: "/w/family" }));
  });

  it("does not follow a `next` to another site", async () => {
    mockApi({ "GET /api/session": () => signedIn() });
    const { router } = renderApp("/login?next=//evil.example");
    await waitFor(() => expect(router.state.location.pathname).toBe("/w/family"));
  });
});

describe("not found", () => {
  it.each(["/nope", "/w/work", "/w/work/settings/members", "/w/family/nope", "/admin/users"])(
    "%s shows the one screen that gives nothing away",
    async (path) => {
      mockApi({ "GET /api/session": () => signedIn() });
      renderApp(path);
      expect(await screen.findByText(missing)).toBeInTheDocument();
      expect(screen.getByRole("heading", { name: "Not found" })).toBeInTheDocument();
    },
  );
});

describe("a workspace that was just made", () => {
  it("is found, although no screen was watching the session", async () => {
    const api = mockApi({ "GET /api/session": () => signedIn({ workspaces: [] }) });
    const { router, queryClient } = renderApp("/no-workspace");
    await screen.findByText("You are in no workspace yet");

    api.mock({ "GET /api/session": () => signedIn() });
    await act(async () => {
      await queryClient.invalidateQueries({ queryKey: keys.session });
      await router.navigate({ to: "/w/$slug", params: { slug: "family" } });
    });

    expect(await screen.findByRole("heading", { name: "Family" })).toBeInTheDocument();
  });
});

describe("moving to another screen", () => {
  it("names it in the title and moves focus to its heading, but not on arrival", async () => {
    mockApi({ "GET /api/session": () => signedIn() });
    const { router } = renderApp("/w/family");
    await screen.findByRole("heading", { name: "Family" });
    await waitFor(() => expect(document.title).toBe("Family · Zettel"));
    expect(document.body).toHaveFocus();

    await act(() => router.navigate({ to: "/account/profile" }));
    await waitFor(() => expect(screen.getByRole("heading", { name: "Profile" })).toHaveFocus());
    expect(document.title).toBe("Profile · Zettel");

    await act(() => router.navigate({ to: "/w/$slug", params: { slug: "nope" } }));
    await waitFor(() => expect(screen.getByRole("heading", { name: "Not found" })).toHaveFocus());
    expect(document.title).toBe("Not found · Zettel");
  });
});

describe("a workspace the person is removed from", () => {
  it("becomes 'not found' under an open screen", async () => {
    const api = mockApi({ "GET /api/session": () => signedIn() });
    const { queryClient } = renderApp("/w/family");
    expect(await screen.findByRole("heading", { name: "Family" })).toBeInTheDocument();

    api.mock({ "GET /api/session": () => signedIn({ workspaces: [] }) });
    await act(() => queryClient.invalidateQueries({ queryKey: keys.session }));

    await waitFor(() => expect(screen.getByRole("heading")).toHaveTextContent("Not found"));
  });
});

describe("when something fails", () => {
  it("says that the server cannot be reached, and tries again", async () => {
    const user = userEvent.setup();
    const api = mockApi({ "GET /api/session": () => apiFailure("unavailable") });
    renderApp("/w/family");
    expect(await screen.findByRole("heading", { name: "Something went wrong" })).toBeVisible();
    // Said once, by the screen, and not in a toast as well.
    expect(screen.getAllByText("Something went wrong on the server. Try again.")).toHaveLength(1);

    api.mock({ "GET /api/session": () => signedIn() });
    await user.click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByRole("heading", { name: "Family" })).toBeInTheDocument();
  });

  it("asks to sign in again above the page, which stays", async () => {
    const user = userEvent.setup();
    mockApi({ "GET /api/session": () => signedIn(), ...emptyLists });
    renderApp("/w/family/settings/members");
    await screen.findByRole("heading", { name: "Members" });

    act(() => signInPrompt.open());

    expect(await screen.findByRole("dialog", { name: "Sign in again" })).toBeInTheDocument();
    // Behind the dialog, and so out of a screen reader's way.
    expect(screen.getByRole("heading", { name: "Members", hidden: true })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Sign in" }));
    expect(leaveFor).toHaveBeenCalledWith("/login?next=%2Fw%2Ffamily%2Fsettings%2Fmembers");

    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });
});
